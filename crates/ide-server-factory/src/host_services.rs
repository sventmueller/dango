//! The factory's services on a server that has no Mac to ask (E302), as the Linux server: the login shell's
//! environment, git and the trust file of this machine, the tokens its own `gh`, `glab` and environment give for a
//! service, and the agents signed in on it. The own agent's keys stay on the Mac, so it does not run here.

use std::path::Path;
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

use ide_agent::{Config, Diagnostics, Endpoint, ModelChoice};
use ide_ci::{Client, Error, HostRule, Network, Transport};
use ide_core::explain::Explained;
use ide_git::{Policy, Repository};
use ide_leitstand::model::detail::ForgeAccess;
use ide_session::accounts::{Chosen, Harness};
use ide_thread::ThreadId;
use splat_i18n::{t, tf};

use crate::Host;
use crate::forge;

/// How often a wait for the environment looks again.
const POLL: Duration = Duration::from_millis(50);

/// The services of the factory on a server without a Mac.
pub struct HostServices {
    login: Arc<OnceLock<&'static [(String, String)]>>,
    git: OnceLock<ide_git::Git>,
    network: Arc<Network>,
    rules: Rules,
}

/// Reads the user's CI host rules as the hub holds them now.
type Rules = Box<dyn Fn() -> Vec<HostRule> + Send + Sync>;

impl HostServices {
    /// The services of `hub`'s factory; the login shell's environment is captured on a thread of its own.
    pub fn new<H: Host + ?Sized>(hub: &Arc<H>) -> HostServices {
        let login = Arc::new(OnceLock::new());
        let (filled, hub) = (Arc::clone(&login), Arc::downgrade(hub));
        let ruling = Weak::clone(&hub);
        let started = std::thread::Builder::new()
            .name("factory-environment".into())
            .spawn(move || capture(&hub, &filled));
        if let Err(why) = started {
            ide_core::diag::report("factory", format!("cannot capture the login environment: {why}"));
        }
        HostServices {
            login,
            git: OnceLock::new(),
            network: Arc::new(Network::new()),
            rules: Box::new(move || ruling.upgrade().map(|hub| hub.ci_host_rules()).unwrap_or_default()),
        }
    }

    fn repo(&self, root: &Path) -> Option<Repository> {
        use ide_leitstand::LoginHost;
        self.git()?.discover(root, Policy::Trusted).ok()
    }
}

fn capture<H: Host + ?Sized>(hub: &Weak<H>, filled: &OnceLock<&'static [(String, String)]>) {
    let captured = match hub.upgrade() {
        Some(hub) => hub.login_environment(),
        None => std::env::vars().collect(),
    };
    // Captured once for the server's life, as the sessions' environment is.
    let _ = filled.set(&*Box::leak(captured.into_boxed_slice()));
}

impl ide_leitstand::LoginHost for HostServices {
    fn login(&self) -> Option<&'static [(String, String)]> {
        self.login.get().copied()
    }

    fn wait_login(&self, timeout: Duration) -> Option<&'static [(String, String)]> {
        let deadline = Instant::now() + timeout;
        while self.login.get().is_none() && Instant::now() < deadline {
            std::thread::sleep(POLL);
        }
        self.login()
    }

    fn git(&self) -> Option<ide_git::Git> {
        if let Some(git) = self.git.get() {
            return Some(git.clone());
        }
        let login = self.login()?;
        let git = ide_git::Git::new(ide_process::Supervisor::global(), login.to_vec());
        Some(self.git.get_or_init(|| git).clone())
    }

    /// The agents use what they are signed in with on this machine.
    fn agent_account(&self, _: Harness) -> Option<Chosen> {
        None
    }
}

impl ide_leitstand::TrustHost for HostServices {
    fn is_trusted(&self, root: &Path) -> bool {
        // The Mac sets the trust over ssh (`ide-server hold`); the server only reads it (E294).
        ide_project::TrustStore::open().is_trusted(root)
    }
}

impl ide_leitstand::ForgeHost for HostServices {
    fn on_lane(&self, job: Box<dyn FnOnce() + Send>) -> bool {
        match std::thread::Builder::new().name("factory-forge".into()).spawn(job) {
            Ok(_) => true,
            Err(why) => {
                ide_core::diag::report("factory", format!("cannot reach the forge: {why}"));
                false
            }
        }
    }

    fn client(&self, root: &Path) -> Result<Client, Error> {
        self.remote_client(root).map(|(_, client)| client)
    }

    fn remote_client(&self, root: &Path) -> Result<(String, Client), Error> {
        use ide_leitstand::LoginHost;
        let not_found = |what: &str| Error::NotFound { what: what.into() };
        let repo = self.repo(root).ok_or_else(|| not_found("git repository"))?;
        let (name, url) = forge::remote(&repo).ok_or_else(|| not_found("remote"))?;
        let candidates = ide_ci::candidates(&url, &(self.rules)());
        let first = candidates.first().ok_or_else(|| not_found("CI service"))?;
        let login = self
            .login()
            .ok_or_else(|| Error::Network("no login shell environment".into()))?;
        let network: Arc<dyn Transport> = self.network.clone();
        let token = forge::auth(login.to_vec()).fresh(first, &*network).map(|c| c.token);
        let forge = ide_ci::locate(&candidates, token.as_deref(), Arc::clone(&network))?;
        Ok((name, Client::new(forge, token, network)))
    }

    fn access(&self, root: &Path) -> ForgeAccess {
        use ide_leitstand::LoginHost;
        let Some((_, url)) = self.repo(root).and_then(|repo| forge::remote(&repo)) else {
            return ForgeAccess::NoRemote;
        };
        let candidates = ide_ci::candidates(&url, &(self.rules)());
        let (Some(first), Some(login)) = (candidates.first(), self.login()) else {
            return ForgeAccess::NoRemote;
        };
        match forge::auth(login.to_vec()).fresh(first, &*self.network) {
            Some(_) => ForgeAccess::Ready,
            None => ForgeAccess::NoToken {
                host: first.host.clone(),
            },
        }
    }

    fn default_branch(&self, root: &Path) -> Option<String> {
        let repo = self.repo(root)?;
        let (name, _) = forge::remote(&repo)?;
        repo.default_branch(&name).ok().flatten()
    }

    fn problem(&self, error: &Error) -> String {
        problem(error)
    }
}

/// A service's refusal in the CI panel's words.
fn problem(error: &Error) -> String {
    match error {
        Error::Unauthorized { host } => tf("{} nimmt den Token nicht an.", &[host]),
        Error::Forbidden { message } => tf("Der Token darf das nicht: {}", &[message]),
        Error::MissingScope { host, scope } if scope.is_empty() => tf(
            "Dem Token von {} fehlen Schreibrechte: bei GitHub für Pull Requests und Issues, bei GitLab der Bereich „api“.",
            &[host],
        ),
        Error::MissingScope { host, scope } => tf("Dem Token von {} fehlt das Recht „{}“.", &[host, scope]),
        Error::NotFound { .. } => t("Das Repository gibt es dort nicht, oder der Token sieht es nicht.").into(),
        Error::RateLimited { .. } => t("Zu viele Anfragen; versuch es gleich noch einmal.").into(),
        Error::Http { status, message } => tf("Der Dienst meldet {}: {}", &[&status.to_string(), message]),
        Error::Network(message) => tf("Der Dienst ist nicht erreichbar: {}", &[message]),
        Error::Decode(message) => tf("Unerwartete Antwort: {}", &[message]),
    }
}

impl ide_leitstand::OwnAgentHost for HostServices {
    fn own_choice(&self) -> Option<(ModelChoice, Endpoint)> {
        None
    }

    fn own_config(&self, _: ThreadId, _: &Path, _: &ModelChoice, _: Arc<dyn Diagnostics>) -> Result<Config, Explained> {
        Err(Explained(
            t("Der eigene Agent läuft nur auf dem Mac, seine Schlüssel bleiben dort.").to_owned(),
        ))
    }
}

#[cfg(test)]
mod tests;
