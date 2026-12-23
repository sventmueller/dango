//! The app as the Leitstand's runtime reaches it (E99): the app context as its `Host` on the main thread, and the
//! services it may call from any thread.

use std::any::Any;
use std::path::Path;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use block2::RcBlock;
use ide_agent::{Config, Diagnostics, Endpoint, ModelChoice};
use ide_core::explain::Explained;
use ide_factory::OrderId;
use ide_factory_client::{Calls, OWN, Route};
use ide_session::SessionId;
use ide_thread::ThreadId;
use ide_ui_agent::own_agent;
use ide_ui_common::notify::{self, Message};
use ide_ui_factory::model::detail::ForgeAccess;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceWillSleepNotification};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSOperationQueue};
use splat_i18n::t;

use crate::context::AppContext;
use crate::leitstand::{Back, remote};
use crate::util::guarded;

impl ide_leitstand::Host for AppContext {
    fn leitstand(&self) -> &ide_leitstand::Leitstand {
        AppContext::leitstand(self)
    }
}

impl ide_factory_client::Return for Back {
    fn with(&self, f: &mut dyn FnMut(&dyn ide_factory_client::Host)) {
        let _ = Back::with(self, |cx| f(&**cx));
    }
}

impl From<Back> for ide_factory_client::Back {
    fn from(back: Back) -> ide_factory_client::Back {
        ide_factory_client::Back::new(back)
    }
}

impl ide_factory_client::Host for AppContext {
    fn factory_calls(&self) -> &Calls {
        self.leitstand_runtime().remote().calls()
    }

    fn factory_back(&self) -> ide_factory_client::Back {
        self.leitstand_runtime().factory_back()
    }

    fn factory_route(&self, root: &Path) -> Option<Route> {
        remote::route(self, root)
    }

    fn factory_client(&self, lane: u64) -> Option<Arc<ide_server::Client>> {
        match lane {
            OWN => self.server().client(),
            slot => self.leitstand_runtime().remote().hosts().client(slot),
        }
    }

    fn factory_blocked(&self, root: &Path) -> Option<String> {
        remote::why_not(root).or_else(|| remote::outdated(self, root))
    }

    fn local_sessions(&self) -> Rc<dyn ide_ui_agent::Sessions> {
        crate::leitstand::tab_sessions(self.back())
    }

    fn served_session(&self, route: &Route, number: u64) -> (SessionId, Rc<dyn ide_ui_agent::Sessions>) {
        match route.lane {
            OWN => (SessionId::new(number), remote::factory_sessions(self.back())),
            slot => (
                ide_server_sessions::numbers::session_of(slot, number),
                remote::host_factory_sessions(self.back(), slot),
            ),
        }
    }
}

impl ide_leitstand::WindowsHost for AppContext {
    fn shows(&self, root: &Path) -> bool {
        self.windows()
            .all()
            .iter()
            .any(|w| !w.is_closed() && w.folder().project_root().as_deref() == Some(root))
    }

    fn refresh_activity(&self, root: &Path) {
        for window in self.windows().all() {
            if window.folder().project_root().as_deref() == Some(root) {
                crate::activity::refresh(&window);
            }
        }
    }

    fn notify(&self, root: &Path, order: &OrderId, title: String, body: &str) {
        let window = self
            .windows()
            .find(|window| window.folder().project().as_deref() == Some(root));
        if let Some(window) = &window
            && !notify::app_in_background()
            && window.window().is_some_and(|window| window.isKeyWindow())
            && window.tabs().selected().is_some()
            && window.tabs().selected() == window.tabs().with_key(&ide_ui_factory::order_tab_key(order))
        {
            return;
        }
        let workspace = window.map_or_else(
            || ide_workspaces::windows::title(None, Some(root), t("Ohne Ordner")),
            |window| crate::window::workspaces::title_of(&window),
        );
        let message = Message {
            title: workspace,
            subtitle: title,
            body: body.to_string(),
        };
        notify::post(&format!("order-{order}"), &message);
    }
}

impl ide_leitstand::ViewsHost for AppContext {
    fn session_fed(&self, id: SessionId) {
        ide_ui_agent::session_fed(self.agent(), id);
    }

    fn draft_started(&self, root: &Path, draft: &str, outcome: Result<OrderId, Vec<String>>) {
        ide_ui_factory::draft_started(self.factory_ui(), root, draft, outcome);
    }
}

impl ide_leitstand::SleepHost for AppContext {
    fn watch_sleep(&self, changed: Box<dyn Fn(bool)>) -> Box<dyn Any> {
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        let queue = NSOperationQueue::mainQueue();
        let changed: std::rc::Rc<dyn Fn(bool)> = changed.into();
        let mut observers = Vec::new();
        for (asleep, name) in [
            // SAFETY: The names are the framework's own constants, which live as long as the process.
            (true, unsafe { NSWorkspaceWillSleepNotification }),
            // SAFETY: The name is the framework's own constant, which lives as long as the process.
            (false, unsafe { NSWorkspaceDidWakeNotification }),
        ] {
            let changed = changed.clone();
            let block = RcBlock::new(move |_: NonNull<NSNotification>| {
                guarded((), || changed(asleep));
            });
            // SAFETY: The main queue runs the block on the main thread, where what it captures lives, and the token is
            // removed when the watch drops.
            let token =
                unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, Some(&queue), &block) };
            observers.push(token);
        }
        Box::new(SleepWatch(observers))
    }
}

/// The observers of the Mac's sleep and wake, removed as it drops.
struct SleepWatch(Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>);

impl Drop for SleepWatch {
    fn drop(&mut self) {
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        for observer in self.0.drain(..) {
            // SAFETY: The token came from this center's block-based `addObserverForName` and is removed only here.
            unsafe { center.removeObserver(observer.as_ref()) };
        }
    }
}

/// What the Leitstand's runtime calls of the app from any thread.
pub(crate) struct LeitstandServices {
    /// The app's keychain, where API key accounts keep their keys.
    pub(crate) secrets: std::sync::Arc<dyn ide_secrets::SecretStore>,
    pub(crate) back: Back,
}

impl ide_leitstand::LoginHost for LeitstandServices {
    fn login(&self) -> Option<&'static [(String, String)]> {
        crate::environment::get()
    }

    fn wait_login(&self, timeout: Duration) -> Option<&'static [(String, String)]> {
        crate::environment::wait(timeout)
    }

    fn git(&self) -> Option<ide_git::Git> {
        ide_ui_git::git()
    }

    fn agent_account(&self, harness: ide_session::accounts::Harness) -> Option<ide_session::accounts::Chosen> {
        crate::agent_accounts::chosen(&*self.secrets, harness)
    }
}

impl ide_leitstand::TrustHost for LeitstandServices {
    fn is_trusted(&self, root: &Path) -> bool {
        crate::trust::is_trusted_from(&self.back, root)
    }
}

impl ide_leitstand::ForgeHost for LeitstandServices {
    fn on_lane(&self, job: Box<dyn FnOnce() + Send>) -> bool {
        crate::ci_panel::on_lane(job, |_| {})
    }

    fn client(&self, root: &Path) -> Result<ide_ci::Client, ide_ci::Error> {
        crate::ci_panel::client(root)
    }

    fn remote_client(&self, root: &Path) -> Result<(String, ide_ci::Client), ide_ci::Error> {
        crate::ci_panel::remote_client(root)
    }

    fn access(&self, root: &Path) -> ForgeAccess {
        crate::ci_panel::access(root)
    }

    fn default_branch(&self, root: &Path) -> Option<String> {
        crate::ci_panel::default_branch(root)
    }
}

impl ide_leitstand::OwnAgentHost for LeitstandServices {
    fn own_choice(&self) -> Option<(ModelChoice, Endpoint)> {
        let choice = own_agent::default_choice()?;
        let endpoint = own_agent::endpoint(&choice.endpoint)?;
        own_agent::usable(&endpoint).then_some((choice, endpoint))
    }

    fn own_config(
        &self,
        thread: ThreadId,
        root: &Path,
        choice: &ModelChoice,
        diagnostics: Arc<dyn Diagnostics>,
    ) -> Result<Config, Explained> {
        own_agent::config(thread, root, choice, true, diagnostics, None)
    }
}
