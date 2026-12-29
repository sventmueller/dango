//! The app as the Leitstand's runtime reaches it (E99): the app context as its `Host` on the main thread;
//! what it may call from any thread is `crate::leitstand::services`'.

use std::any::Any;
use std::path::Path;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::Arc;

use block2::RcBlock;
use ide_factory::OrderId;
use ide_factory_client::{Calls, OWN, Route};
use ide_session::SessionId;
use ide_ui_common::notify::{self, Message};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceWillSleepNotification};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSOperationQueue};
use splat_i18n::t;

use crate::leitstand::remote;
use crate::util::guarded;
use crate::window::{AppContext, Back};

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
        crate::leitstand::factory_back(self)
    }

    fn factory_route(&self, root: &Path) -> Option<Route> {
        remote::route(self, root)
    }

    fn factory_needed(&self, root: &Path) {
        if !remote::is_remote(root) {
            crate::server_link::needed(self);
        }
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

    fn served_session(&self, route: &Route, there: SessionId) -> (SessionId, Rc<dyn ide_ui_agent::Sessions>) {
        match route.lane {
            OWN => (there, remote::factory_sessions(self.back())),
            slot => (
                ide_server_sessions::numbers::session_of(slot, there.get()),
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
        if self.central().keeps_quiet() {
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
