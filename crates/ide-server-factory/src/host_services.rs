//! The factory's services on a server that has no Mac to ask (E302), as the Linux server: the login shell's
//! environment, git and the trust file of this machine, the tokens its own `gh`, `glab` and environment give for a
//! service, and the agents signed in on it. The own agent's keys stay on the Mac, so it does not run here.

use std::path::Path;
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

use ide_agent::{Config, Diagnostics, Endpoint, ModelChoice};
use ide_ci::{Client, Error, HostRule, Network, Transport, Unsaved};
use ide_core::explain::{Explain, Explained};
use ide_factory::ids::BranchName;
use ide_git::{Policy, Repository};
use ide_leitstand::LimitedOrder;
use ide_leitstand::model::detail::ForgeAccess;
use ide_leitstand::wire::AccountLimit;
use ide_session::accounts::{Chosen, Harness};
use ide_session::turns::Turns;
use ide_thread::ThreadId;
use splat_i18n::t;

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
    unsaved: Unsaved,
    accounts: Accounts,
    keeps_codex_out: Box<dyn Fn() -> bool + Send + Sync>,
    limited: Box<Limited>,
}

/// Runs the agent of an order in bounds the hub draws.
type Limited = dyn Fn(LimitedOrder) -> Result<Arc<dyn Turns>, Explained> + Send + Sync;

/// Reads the user's CI host rules as the hub holds them now.
type Rules = Box<dyn Fn() -> Vec<HostRule> + Send + Sync>;

/// The accounts of this machine's agents as the hub keeps them.
struct Accounts {
    chosen: Box<dyn Fn(Harness) -> Option<Chosen> + Send + Sync>,
    reached: Box<Reached>,
}

/// Takes in that an account reached a limit; the name of the one that takes over.
type Reached = dyn Fn(&AccountLimit) -> Option<String> + Send + Sync;

impl HostServices {
    /// The services of `hub`'s factory; the login shell's environment is captured on a thread of its own.
    pub fn new<H: Host + ?Sized>(hub: &Arc<H>) -> HostServices {
        let login = Arc::new(OnceLock::new());
        let unsaved = hub.unsaved_tokens();
        let (filled, hub) = (Arc::clone(&login), Arc::downgrade(hub));
        let ruling = Weak::clone(&hub);
        let (choosing, switching, keeping) = (Weak::clone(&hub), Weak::clone(&hub), Weak::clone(&hub));
        let limiting = Weak::clone(&hub);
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
            // Without the hub the server ends, and nobody asks for a forge any more.
            rules: Box::new(move || ruling.upgrade().map(|hub| hub.ci_host_rules()).unwrap_or_default()),
            unsaved,
            accounts: Accounts {
                chosen: Box::new(move |harness| choosing.upgrade()?.agent_account(harness)),
                reached: Box::new(move |limit| switching.upgrade()?.limit_reached(limit)),
            },
            keeps_codex_out: Box::new(move || keeping.upgrade().is_some_and(|hub| hub.keeps_codex_out())),
            limited: Box::new(move |order| {
                let hub = limiting.upgrade().ok_or_else(ide_leitstand::nowhere)?;
                hub.limited_turns(order)
            }),
        }
    }

    fn auth(&self, login: &[(String, String)]) -> ide_ci::Auth {
        forge::auth(login.to_vec(), self.unsaved.clone())
    }

    fn repo(&self, root: &Path) -> ide_git::Result<Repository> {
        use ide_leitstand::LoginHost;
        let git = self.git().ok_or_else(|| ide_git::Error::Unexpected {
            what: "no login shell environment".into(),
        })?;
        git.discover(root, Policy::Trusted)
    }

    /// The remote of the folder at `root`, `None` for one without a repository or a remote.
    fn remote(&self, root: &Path) -> ide_git::Result<Option<(String, String)>> {
        match self.repo(root) {
            Ok(repo) => forge::remote(&repo),
            Err(ide_git::Error::NotARepository { .. }) => Ok(None),
            Err(error) => Err(error),
        }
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

    fn agent_account(&self, harness: Harness) -> Result<Option<Chosen>, Explained> {
        if harness == Harness::Codex && (self.keeps_codex_out)() {
            let why = t("Aufträge mit Codex ruhen auf diesem Server, solange er Zugänge oder Schlüssel speichert.");
            return Err(Explained(why.to_owned()));
        }
        Ok((self.accounts.chosen)(harness))
    }

    fn limit_reached(&self, limit: &AccountLimit) -> Option<String> {
        (self.accounts.reached)(limit)
    }
}

impl ide_leitstand::TrustHost for HostServices {
    fn is_trusted(&self, root: &Path) -> bool {
        // The Mac sets the trust over ssh (`ide-server hold`); the server only reads it.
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
        let login = self
            .login()
            .ok_or_else(|| Error::Network("no login shell environment".into()))?;
        let not_found = |what: &str| Error::NotFound { what: what.into() };
        let repo = self.repo(root).map_err(|error| match error {
            ide_git::Error::NotARepository { .. } => not_found("git repository"),
            error => Error::Network(error.explain()),
        })?;
        let remote = forge::remote(&repo).map_err(|error| Error::Network(error.explain()))?;
        let (name, url) = remote.ok_or_else(|| not_found("remote"))?;
        let candidates = ide_ci::candidates(&url, &(self.rules)());
        let first = candidates.first().ok_or_else(|| not_found("CI service"))?;
        let network: Arc<dyn Transport> = self.network.clone();
        let token = self.auth(login).fresh(first, &*network).map(|c| c.token);
        let forge = ide_ci::locate(&candidates, token.as_deref(), Arc::clone(&network))?;
        Ok((name, Client::new(forge, token, network)))
    }

    fn access(&self, root: &Path) -> ForgeAccess {
        use ide_leitstand::LoginHost;
        let url = match self.remote(root) {
            Ok(Some((_, url))) => url,
            Ok(None) => return ForgeAccess::NoRemote,
            Err(error) => {
                ide_core::diag::report("factory", format!("cannot read a folder's remote: {}", error.explain()));
                return ForgeAccess::Unknown;
            }
        };
        let candidates = ide_ci::candidates(&url, &(self.rules)());
        let (Some(first), Some(login)) = (candidates.first(), self.login()) else {
            return ForgeAccess::NoRemote;
        };
        match self.auth(login).fresh(first, &*self.network) {
            Some(_) => ForgeAccess::Ready,
            None => ForgeAccess::NoToken {
                host: first.host.clone(),
            },
        }
    }

    fn default_branch(&self, root: &Path) -> Option<BranchName> {
        let read = || {
            let repo = self.repo(root)?;
            let Some((remote, _)) = forge::remote(&repo)? else {
                return Ok(None);
            };
            repo.default_branch(&remote)
        };
        match read() {
            Ok(branch) => branch.map(BranchName::new),
            Err(ide_git::Error::NotARepository { .. }) => None,
            Err(error) => {
                ide_core::diag::report("reading the default branch of a folder's remote", error.explain());
                None
            }
        }
    }
}

impl ide_leitstand::LimitedHost for HostServices {
    fn limited_turns(&self, order: LimitedOrder) -> Result<Arc<dyn Turns>, Explained> {
        (self.limited)(order)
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
