//! Tokens, strictly per host: the app's keychain entry first, then what `gh` or `glab` are logged in with, then the
//! login shell's environment. A token is only ever sent to the host it was found for.
//!
//! Signing in through the browser (GitHub's device flow, GitLab's OAuth with PKCE) needs an OAuth app registered for
//! the product, which waits for the owner's approval (E12); `browser_login` says whether it is there.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_process::{Kind as ProcessKind, Supervisor};
pub use ide_secrets::{Keychain, Memory, SecretError, SecretStore};

use crate::forge::{Forge, Kind};
use crate::http::Transport;
use crate::kept::Kept;
use crate::oauth::Grant;
use crate::renewal::{self, Unsaved};

/// Where a token came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// The app's keychain entry for the host.
    Keychain,
    /// `gh auth token`.
    Gh,
    /// `glab auth status --show-token`.
    Glab,
    /// This variable of the login shell's environment.
    Environment(&'static str),
}

/// A token for one host.
#[derive(Clone, PartialEq, Eq)]
pub struct Credential {
    pub(crate) host: String,
    pub token: String,
    pub source: Source,
    /// The account it belongs to, where the app keeps it.
    pub account: Option<String>,
}

/// What is reported as failed when a service's tool did not say its token.
const ASKING: &str = "asking a tool for its CI token";

/// How long a renewal waits for another one of the same host, which may wait for the network.
const LOCK_WAIT: Duration = Duration::from_secs(30);

/// The app's own token for a host, with its account unless it was kept before accounts.
type Own = (Option<String>, Kept);

impl std::fmt::Debug for Credential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credential")
            .field("host", &self.host)
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

/// Why a token was not kept.
#[derive(Debug)]
pub enum SaveError {
    /// The keychain refused it.
    Store(SecretError),
    Encode(serde_json::Error),
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SaveError::Store(error) => write!(f, "{error}"),
            SaveError::Encode(error) => write!(f, "the token could not be written: {error}"),
        }
    }
}

impl std::error::Error for SaveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SaveError::Store(error) => Some(error),
            SaveError::Encode(error) => Some(error),
        }
    }
}

impl From<SecretError> for SaveError {
    fn from(error: SecretError) -> SaveError {
        SaveError::Store(error)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Printed {
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

/// Runs the command-line tools of the services.
pub trait Commands: Send + Sync {
    /// What `program` with `args` printed; `None` when it is not installed or did not end in time.
    fn run(&self, program: &str, args: &[&str]) -> Option<Printed>;
}

/// Programs from the login shell's PATH, started through the supervisor in the home folder, so no repository's
/// configuration takes part.
pub struct Supervised {
    supervisor: Supervisor,
    environment: Vec<(String, String)>,
    timeout: Duration,
}

impl Supervised {
    /// Programs run with the login shell's `environment`, stopped after `timeout`.
    pub fn new(supervisor: &Supervisor, environment: Vec<(String, String)>, timeout: Duration) -> Supervised {
        Supervised {
            supervisor: supervisor.clone(),
            environment,
            timeout,
        }
    }

    fn variable(&self, name: &str) -> Option<&str> {
        self.environment
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    fn find(&self, program: &str) -> Option<PathBuf> {
        std::env::split_paths(self.variable("PATH")?)
            .map(|dir| dir.join(program))
            .find(|path| path.is_file())
    }
}

impl Commands for Supervised {
    fn run(&self, program: &str, args: &[&str]) -> Option<Printed> {
        let path = self.find(program)?;
        let mut command = Command::new(&path);
        command
            .args(args)
            .env_clear()
            .envs(self.environment.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(home) = self.variable("HOME") {
            command.current_dir(home);
        }
        let spawned = match self.supervisor.spawn(command, ProcessKind::Tool, program) {
            Ok(spawned) => spawned,
            Err(error) => {
                ide_core::diag::report(ASKING, format!("{program}: {error}"));
                return None;
            }
        };
        let read = |pipe: Option<Box<dyn Read + Send>>| {
            let program = program.to_string();
            std::thread::spawn(move || {
                let mut text = Vec::new();
                if let Some(mut pipe) = pipe
                    && let Err(error) = pipe.by_ref().take(64 * 1024).read_to_end(&mut text)
                {
                    ide_core::diag::report(ASKING, format!("reading what {program} said: {error}"));
                    // Half a token must not be taken for one.
                    text.clear();
                }
                String::from_utf8_lossy(&text).into_owned()
            })
        };
        let out = read(spawned.stdout.map(|p| Box::new(p) as Box<dyn Read + Send>));
        let err = read(spawned.stderr.map(|p| Box::new(p) as Box<dyn Read + Send>));
        let deadline = Instant::now() + self.timeout;
        while !(out.is_finished() && err.is_finished()) {
            if Instant::now() >= deadline {
                self.supervisor.stop(spawned.id, Duration::from_millis(300));
                ide_core::diag::report(ASKING, format!("{program} did not answer within {:?}", self.timeout));
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Some(Printed {
            stdout: out.join().unwrap_or_default(),
            stderr: err.join().unwrap_or_default(),
        })
    }
}

/// Finds and keeps the tokens of hosts.
#[derive(Clone)]
pub struct Auth {
    store: Arc<dyn SecretStore>,
    commands: Arc<dyn Commands>,
    environment: Vec<(String, String)>,
    unsaved: Unsaved,
    /// The folder of the renewals' locks; the app's data folder where none is named.
    locks: Option<PathBuf>,
}

impl Auth {
    pub fn new(store: Arc<dyn SecretStore>, commands: Arc<dyn Commands>, environment: Vec<(String, String)>) -> Auth {
        Auth {
            store,
            commands,
            environment,
            unsaved: Unsaved::default(),
            locks: None,
        }
    }

    /// Shares `unsaved` with the other keepers of the process that read the same store.
    #[must_use]
    pub fn sharing(self, unsaved: Unsaved) -> Auth {
        Auth { unsaved, ..self }
    }

    /// Takes the locks of renewals in `dir` instead of the app's data folder, as tests do.
    #[must_use]
    pub fn locking_in(self, dir: PathBuf) -> Auth {
        Auth {
            locks: Some(dir),
            ..self
        }
    }

    /// The token for the host of `forge`: the app's own, then the command-line tool's, then the environment's.
    pub fn find(&self, forge: &Forge) -> Option<Credential> {
        match self.kept(forge) {
            Some(own) => Some(own_credential(forge, own)),
            None => self.elsewhere(forge),
        }
    }

    /// The token of the command-line tool or the environment for the host of `forge`.
    fn elsewhere(&self, forge: &Forge) -> Option<Credential> {
        let credential = |token: String, source: Source| Credential {
            host: forge.host.clone(),
            token,
            source,
            account: None,
        };
        let from_tool = match forge.kind {
            Kind::GitHub => self
                .commands
                .run("gh", &["auth", "token", "--hostname", &forge.host])
                .and_then(|p| gh_token(&p))
                .map(|t| (t, Source::Gh)),
            Kind::GitLab => self
                .commands
                .run(
                    "glab",
                    &[
                        "auth",
                        "status",
                        "--hostname",
                        &forge.host,
                        "--show-token",
                        "--output",
                        "json",
                    ],
                )
                .and_then(|p| glab_token(&p))
                .map(|t| (t, Source::Glab)),
            Kind::Forgejo | Kind::Gitea => None,
        };
        if let Some((token, source)) = from_tool {
            return Some(credential(token, source));
        }
        self.environment_token(forge)
            .map(|(token, name)| credential(token, Source::Environment(name)))
    }

    /// The token for the host of `forge` as `find` gives it, renewed first when the app keeps it with a refresh token
    /// and it expires soon; a renewal that fails leaves the old one, which the service then refuses.
    pub fn fresh(&self, forge: &Forge, transport: &dyn Transport) -> Option<Credential> {
        let mut own = self.kept(forge);
        if own.as_ref().is_some_and(|(_, kept)| kept.is_due()) || self.unsaved.held(&host_account(forge)).is_some() {
            own = self.renewed(forge, transport, Kept::is_due);
        }
        match own {
            Some(own) => Some(own_credential(forge, own)),
            None => self.elsewhere(forge),
        }
    }

    /// The app's own token for the host of `forge` in place of `refused`, which the service turned down; `None` when
    /// there is nothing to renew it with or the service refuses that too.
    pub fn renew(&self, forge: &Forge, transport: &dyn Transport, refused: &str) -> Option<Credential> {
        let found = self.find(forge)?;
        if found.token != refused {
            return Some(found);
        }
        let after = self.renewed(forge, transport, |kept| kept.token == refused)?;
        (after.1.token != refused).then(|| own_credential(forge, after))
    }

    /// The app's own token for the host of `forge` once no one else renews it, renewed if it is then still `wanted`:
    /// another thread or process may have done so meanwhile.
    fn renewed(&self, forge: &Forge, transport: &dyn Transport, wanted: impl Fn(&Kept) -> bool) -> Option<Own> {
        let host = host_account(forge);
        let locks = (self.locks.clone()).unwrap_or_else(|| ide_core::data_dir().join("ci-locks"));
        let _renewing = match renewal::lock(&locks, &host, LOCK_WAIT) {
            Ok(lock) => lock,
            Err(error) => {
                ide_core::diag::report("waiting to renew a CI token", error);
                return self.kept(forge);
            }
        };
        let (name, kept) = self.kept(forge)?;
        self.save_again(forge);
        let (true, Some(account), Some(refresh), Some(client)) = (wanted(&kept), &name, &kept.refresh, &kept.client)
        else {
            return Some((name, kept));
        };
        let redirect = crate::oauth::redirect_uri(crate::oauth::CALLBACK_PORT);
        let grant = match crate::oauth::refresh_grant(transport, &forge.web, client, refresh, &redirect) {
            Ok(grant) => grant,
            Err(error) => {
                ide_core::diag::report("renewing a CI token", format!("{}: {error:?}", forge.host));
                return Some((name, kept));
            }
        };
        let renewed = Kept::of(&grant, client);
        if let Err(error) = self.keep(forge, account, &renewed) {
            ide_core::diag::report("keeping a renewed CI token", error);
            self.unsaved.hold(&host, account, renewed.clone(), refresh.clone());
        } else {
            self.unsaved.let_go(&host);
        }
        Some((name, renewed))
    }

    /// Hands the store the renewed token it did not take before; only under the lock, so no newer one is overwritten.
    fn save_again(&self, forge: &Forge) {
        let host = host_account(forge);
        let Some(held) = self.unsaved.held(&host) else { return };
        if self.stored(forge).is_err() {
            return;
        }
        match self.keep(forge, &held.account, &held.kept) {
            Ok(()) => self.unsaved.let_go(&host),
            Err(error) => ide_core::diag::report("keeping a renewed CI token", error),
        }
    }

    /// Keeps `token`, which `account` typed in, as the app's own for the host of `forge`.
    pub fn save(&self, forge: &Forge, account: &str, token: &str) -> Result<(), SaveError> {
        self.keep(
            forge,
            account,
            &Kept {
                token: token.trim().to_string(),
                refresh: None,
                expires: None,
                client: None,
            },
        )
    }

    /// Keeps what signing in as `account` through the OAuth client `client` gave, for the host of `forge`.
    pub fn save_grant(&self, forge: &Forge, account: &str, grant: &Grant, client: &str) -> Result<(), SaveError> {
        self.keep(forge, account, &Kept::of(grant, client))
    }

    /// Forgets the app's own token for the host of `forge`; tokens of the tools and the environment stay theirs.
    pub fn forget(&self, forge: &Forge) -> Result<(), SecretError> {
        self.unsaved.let_go(&host_account(forge));
        if let Some(name) = self.store.get(&host_account(forge))? {
            self.store.delete(&secret_account(forge, &name))?;
        }
        self.store.delete(&host_account(forge))
    }

    /// The account the app signed in with on the host of `forge`, and what it keeps for it. Before accounts, the
    /// host's item held the token itself; such a token still counts, without an account.
    fn kept(&self, forge: &Forge) -> Option<Own> {
        let host = host_account(forge);
        let (name, secret) = match self.stored(forge) {
            Ok(Some((name, Some(secret)))) => (name, secret),
            Ok(Some((token, None))) => {
                let token = Kept {
                    token,
                    refresh: None,
                    expires: None,
                    client: None,
                };
                return Some((None, token));
            }
            Ok(None) => return None,
            Err(error) => {
                // A Linux server has no keychain at all, which its every call would report.
                if cfg!(target_vendor = "apple") {
                    ide_core::diag::report("reading a CI token", error);
                }
                return self.unsaved.held(&host).map(|held| (Some(held.account), held.kept));
            }
        };
        let Ok(kept) = serde_json::from_str::<Kept>(&secret) else {
            ide_core::diag::report(
                "reading a CI token",
                format!("what is kept for {} is damaged", forge.host),
            );
            return None;
        };
        let kept = self.unsaved.in_place_of(&host, &name, &kept).unwrap_or(kept);
        Some((Some(name), kept))
    }

    /// The host's item in the store and the secret of the account it names, if there is one.
    fn stored(&self, forge: &Forge) -> Result<Option<(String, Option<String>)>, SecretError> {
        let Some(name) = self.store.get(&host_account(forge))? else {
            return Ok(None);
        };
        let secret = self.store.get(&secret_account(forge, &name))?;
        Ok(Some((name, secret)))
    }

    fn keep(&self, forge: &Forge, account: &str, kept: &Kept) -> Result<(), SaveError> {
        let text = serde_json::to_string(kept).map_err(SaveError::Encode)?;
        self.store.set(&secret_account(forge, account), &text)?;
        Ok(self.store.set(&host_account(forge), account)?)
    }

    /// The variables the services' tools read, each only for the host it is meant for.
    fn environment_token(&self, forge: &Forge) -> Option<(String, &'static str)> {
        let get = |name: &str| {
            self.environment
                .iter()
                .find(|(n, v)| n == name && !v.trim().is_empty())
                .map(|(_, v)| v.trim().to_string())
        };
        let host_of = |name: &str| get(name).map(|h| bare_host(&h));
        let names: &[&'static str] = match forge.kind {
            Kind::GitHub if forge.host == "github.com" => &["GH_TOKEN", "GITHUB_TOKEN"],
            Kind::GitHub if host_of("GH_HOST").as_deref() == Some(forge.host.as_str()) => {
                &["GH_ENTERPRISE_TOKEN", "GITHUB_ENTERPRISE_TOKEN"]
            }
            Kind::GitLab if host_of("GITLAB_HOST").unwrap_or_else(|| "gitlab.com".into()) == forge.host => {
                &["GITLAB_TOKEN"]
            }
            Kind::Forgejo if host_of("FORGEJO_HOST").as_deref() == Some(forge.host.as_str()) => &["FORGEJO_TOKEN"],
            Kind::Gitea if host_of("GITEA_SERVER_URL").as_deref() == Some(forge.host.as_str()) => {
                &["GITEA_SERVER_TOKEN"]
            }
            _ => &[],
        };
        names.iter().find_map(|name| get(name).map(|token| (token, *name)))
    }
}

fn own_credential(forge: &Forge, (account, kept): Own) -> Credential {
    Credential {
        host: forge.host.clone(),
        token: kept.token,
        source: Source::Keychain,
        account,
    }
}

/// The product's own OAuth client for `forge`: on github.com and gitlab.com, once registered. Other hosts need the
/// id of an OAuth app registered there, which the user enters.
pub fn product_client(forge: &Forge) -> Option<&'static str> {
    let id = match (forge.kind, forge.host.as_str()) {
        (Kind::GitHub, "github.com") => ide_product::GITHUB_OAUTH_CLIENT_ID,
        (Kind::GitLab, "gitlab.com") => ide_product::GITLAB_COM_OAUTH_APPLICATION_ID,
        _ => return None,
    };
    (!id.is_empty()).then_some(id)
}

/// Whether the app can sign in to `forge` through the browser; Forgejo and Gitea take a token the user types.
pub fn signs_in_by_browser(forge: &Forge) -> bool {
    matches!(forge.kind, Kind::GitHub | Kind::GitLab)
}

/// Whether `forge` is on a host where the product's OAuth app lives, rather than one the user names an app for.
pub fn is_public_host(forge: &Forge) -> bool {
    matches!(forge.host.as_str(), "github.com" | "gitlab.com")
}

/// How a host without a keychain, such as a Linux server, gets a token for `forge`: the tool to log in with there, or
/// the variables of the login shell's environment `Auth::find` reads for its host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignIn {
    /// The host the token is for.
    pub host: String,
    /// The command to run on the host, such as `gh auth login --hostname github.com`; empty for a service without one.
    pub command: String,
    /// The variables that carry a token for it, with any that must name the host first, such as `GH_HOST=…`.
    pub variables: Vec<String>,
}

impl SignIn {
    /// What `forge` needs to be signed in to without the app's keychain.
    pub fn of(forge: &Forge) -> SignIn {
        let host = forge.host.clone();
        let (command, variables) = match forge.kind {
            Kind::GitHub if host == "github.com" => ("gh", vec!["GH_TOKEN".into(), "GITHUB_TOKEN".into()]),
            Kind::GitHub => (
                "gh",
                vec![format!(
                    "GH_HOST={host} with GH_ENTERPRISE_TOKEN or GITHUB_ENTERPRISE_TOKEN"
                )],
            ),
            Kind::GitLab if host == "gitlab.com" => ("glab", vec!["GITLAB_TOKEN".into()]),
            Kind::GitLab => ("glab", vec![format!("GITLAB_HOST={host} with GITLAB_TOKEN")]),
            Kind::Forgejo => ("", vec![format!("FORGEJO_HOST={host} with FORGEJO_TOKEN")]),
            Kind::Gitea => (
                "",
                vec![format!("GITEA_SERVER_URL=https://{host} with GITEA_SERVER_TOKEN")],
            ),
        };
        SignIn {
            command: if command.is_empty() {
                String::new()
            } else {
                format!("{command} auth login --hostname {host}")
            },
            variables,
            host,
        }
    }
}

impl std::fmt::Display for SignIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (host, variables) = (&self.host, self.variables.join(" or "));
        if self.command.is_empty() {
            return write!(f, "no token for {host}: set {variables} in this host's login shell");
        }
        let command = &self.command;
        write!(
            f,
            "no token for {host}: run `{command}` on this host, or set {variables} in its login shell"
        )
    }
}

/// The keychain account that names which account of the host of `forge` the app signed in with.
fn host_account(forge: &Forge) -> String {
    format!("ci:{}:{}", forge.kind.word(), forge.host)
}

/// The keychain account that keeps the token of `account` on the host of `forge`.
fn secret_account(forge: &Forge, account: &str) -> String {
    format!("ci:{}:{}:{account}", forge.kind.word(), forge.host)
}

/// `https://gitlab.example.com/` as `gitlab.example.com`.
fn bare_host(text: &str) -> String {
    let text = text.split_once("://").map_or(text, |(_, rest)| rest);
    text.split('/').next().unwrap_or(text).to_ascii_lowercase()
}

/// The token `gh auth token` printed.
fn gh_token(printed: &Printed) -> Option<String> {
    let token = printed.stdout.trim();
    (!token.is_empty() && !token.contains(char::is_whitespace)).then(|| token.to_string())
}

/// The token `glab auth status --show-token` printed, as JSON or as text.
fn glab_token(printed: &Printed) -> Option<String> {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(printed.stdout.trim()) {
        let token = value
            .get("hosts")
            .and_then(|h| h.as_array())
            .and_then(|hosts| hosts.iter().find_map(|h| h.get("token")?.as_str()));
        return token.filter(|t| usable(t)).map(str::to_string);
    }
    format!("{}\n{}", printed.stdout, printed.stderr)
        .lines()
        .find_map(|line| line.split_once("Token:").map(|(_, t)| t.trim().to_string()))
        .filter(|t| usable(t))
}

/// Whether a printed token is one, not a masked placeholder.
fn usable(token: &str) -> bool {
    !token.is_empty() && !token.contains(char::is_whitespace) && token.chars().any(|c| c != '*')
}

#[cfg(test)]
mod tests;
