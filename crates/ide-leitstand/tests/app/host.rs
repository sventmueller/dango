//! What the runtime reaches of the app: one window that shows every folder, a login shell's environment with the
//! system's tools alone, a service only where the test brings one, and no own agent.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ide_agent::{Config, Diagnostics, Endpoint, ModelChoice};
use ide_core::explain::Explained;
use ide_factory::OrderId;
use ide_leitstand::Leitstand;
use ide_leitstand::model::detail::ForgeAccess;
use ide_session::SessionId;

#[derive(Default)]
pub(super) struct Host {
    pub(super) leitstand: Leitstand,
}

impl ide_leitstand::Host for Host {
    fn leitstand(&self) -> &Leitstand {
        &self.leitstand
    }
}

impl ide_leitstand::WindowsHost for Host {
    fn shows(&self, _root: &Path) -> bool {
        true
    }
    fn refresh_activity(&self, _root: &Path) {}
    fn notify(&self, _root: &Path, _order: &OrderId, _title: String, _body: &str) {}
}

impl ide_leitstand::ViewsHost for Host {
    fn session_fed(&self, _id: SessionId) {}
    fn draft_started(&self, _root: &Path, _draft: &str, _outcome: Result<OrderId, Vec<String>>) {}
}

impl ide_leitstand::SleepHost for Host {
    fn watch_sleep(&self, _changed: Box<dyn Fn(bool)>) -> Box<dyn std::any::Any> {
        Box::new(())
    }
}

pub(super) struct Services {
    login: &'static [(String, String)],
    /// The service the folder's remote is on; `None` for a folder without a remote.
    forge: Option<ide_ci::Client>,
}

impl Services {
    pub(super) fn new(home: &Path, forge: Option<ide_ci::Client>) -> Services {
        let login = vec![
            ("PATH".into(), "/usr/bin:/bin:/usr/sbin:/sbin".into()),
            ("HOME".into(), home.to_string_lossy().into_owned()),
        ];
        Services {
            login: Vec::leak(login),
            forge,
        }
    }
}

impl ide_leitstand::LoginHost for Services {
    fn login(&self) -> Option<&'static [(String, String)]> {
        Some(self.login)
    }

    fn wait_login(&self, _timeout: Duration) -> Option<&'static [(String, String)]> {
        self.login()
    }

    fn git(&self) -> Option<ide_git::Git> {
        None
    }

    fn agent_account(
        &self,
        _: ide_session::accounts::Harness,
    ) -> Result<Option<ide_session::accounts::Chosen>, Explained> {
        Ok(None)
    }
}

impl ide_leitstand::TrustHost for Services {
    fn is_trusted(&self, _root: &Path) -> bool {
        true
    }
}

fn no_remote() -> ide_ci::Error {
    ide_ci::Error::NotFound {
        what: "a remote".into(),
    }
}

impl ide_leitstand::ForgeHost for Services {
    fn on_lane(&self, job: Box<dyn FnOnce() + Send>) -> bool {
        ide_core::thread::detach("orders-forge", job).is_ok()
    }
    fn client(&self, _root: &Path) -> Result<ide_ci::Client, ide_ci::Error> {
        self.forge.clone().ok_or_else(no_remote)
    }
    fn remote_client(&self, _root: &Path) -> Result<(String, ide_ci::Client), ide_ci::Error> {
        Err(no_remote())
    }
    fn access(&self, _root: &Path) -> ForgeAccess {
        ForgeAccess::NoRemote
    }
    fn default_branch(&self, _root: &Path) -> Option<ide_factory::ids::BranchName> {
        None
    }
}

impl ide_leitstand::LimitedHost for Services {}

impl ide_leitstand::OwnAgentHost for Services {
    fn own_choice(&self) -> Option<(ModelChoice, Endpoint)> {
        None
    }

    fn own_config(
        &self,
        _thread: ide_thread::ThreadId,
        _root: &Path,
        _choice: &ModelChoice,
        _diagnostics: Arc<dyn Diagnostics>,
    ) -> Result<Config, Explained> {
        Err(Explained("no own agent".into()))
    }
}
