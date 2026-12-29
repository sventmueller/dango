//! The app as the Leitstand reaches it (E99): on the main thread its `Host`, which holds the Leitstand, through the
//! way back work carries (E143); on any thread its `Services`, handed over once as the app starts. Each is made of
//! small traits by concern.

use std::any::Any;
use std::path::Path;
use std::time::Duration;

use ide_agent::{Config, Diagnostics, Endpoint, ModelChoice};
use ide_core::explain::Explained;
use ide_factory::OrderId;
use ide_factory::ids::BranchName;
use ide_session::SessionId;
use ide_thread::ThreadId;

use crate::limited_orders::LimitedHost;
use crate::model::detail::ForgeAccess;

/// The app's windows, as the Leitstand reaches them by folder.
pub trait WindowsHost {
    fn shows(&self, root: &Path) -> bool;
    /// Tells the activity views of the windows of `root` that its sessions changed.
    fn refresh_activity(&self, root: &Path);
    /// Posts the notification `body` about the order `order` of `root` titled `title`, unless the user looks at the
    /// order's tab.
    fn notify(&self, root: &Path, order: &OrderId, title: String, body: &str);
}

pub trait ViewsHost {
    /// The AI tabs on session `id` take what its driver published for them.
    fn session_fed(&self, id: SessionId);
    /// The draft `draft` of `root` started as the order `outcome` names, or the words of what kept it back.
    fn draft_started(&self, root: &Path, draft: &str, outcome: Result<OrderId, Vec<String>>);
}

pub trait SleepHost {
    /// Calls `changed` on the main thread with true when the Mac goes to sleep and false when it woke up, for as
    /// long as what it returns is kept.
    fn watch_sleep(&self, changed: Box<dyn Fn(bool)>) -> Box<dyn Any>;
}

/// What the Leitstand needs of the app on any thread.
pub trait Services: LoginHost + TrustHost + ForgeHost + OwnAgentHost + LimitedHost + Send + Sync {}

impl<T: LoginHost + TrustHost + ForgeHost + OwnAgentHost + LimitedHost + Send + Sync> Services for T {}

/// The login shell's environment and the git found with it.
pub trait LoginHost {
    /// The environment, once it is known.
    fn login(&self) -> Option<&'static [(String, String)]>;
    /// The environment, waiting up to `timeout` for it.
    fn wait_login(&self, timeout: Duration) -> Option<&'static [(String, String)]>;
    /// The git of the login shell's environment, the user's own pushes use; `None` without that environment.
    fn git(&self) -> Option<ide_git::Git>;
    /// The account of `harness` an order's session runs with; `None` where the agent uses its own login, and an error
    /// where nobody could say which account the user chose, so that no order runs on another, or where no order may run
    /// with the agent now.
    fn agent_account(
        &self,
        harness: ide_session::accounts::Harness,
    ) -> Result<Option<ide_session::accounts::Chosen>, Explained>;
    /// An account reached `limit`; the name of the one that takes over from it, where the user wants that.
    fn limit_reached(&self, limit: &ide_leitstand_wire::AccountLimit) -> Option<String> {
        let _ = limit;
        None
    }
}

pub trait TrustHost {
    fn is_trusted(&self, root: &Path) -> bool;
}

/// The service a folder's remote is on, as the CI panel reaches it.
pub trait ForgeHost {
    /// Runs `job` on the CI lane; false when the lane takes no more work.
    fn on_lane(&self, job: Box<dyn FnOnce() + Send>) -> bool;
    /// The client of `root`'s service; blocks on the network.
    fn client(&self, root: &Path) -> Result<ide_ci::Client, ide_ci::Error>;
    /// The name of `root`'s remote with the client of its service; blocks on the network.
    fn remote_client(&self, root: &Path) -> Result<(String, ide_ci::Client), ide_ci::Error>;
    fn access(&self, root: &Path) -> ForgeAccess;
    /// The branch the HEAD of `root`'s remote points at.
    fn default_branch(&self, root: &Path) -> Option<BranchName>;
}

pub trait OwnAgentHost {
    /// The model a new thread starts with and its endpoint, when that endpoint can be asked.
    fn own_choice(&self) -> Option<(ModelChoice, Endpoint)>;
    /// The configuration of a sandboxed session of the own agent on `thread` in `root` with `choice`.
    fn own_config(
        &self,
        thread: ThreadId,
        root: &Path,
        choice: &ModelChoice,
        diagnostics: std::sync::Arc<dyn Diagnostics>,
    ) -> Result<Config, Explained>;
}
