//! The app's side of the Leitstand (E99): the runtime of `ide_leitstand` in the app context with the way back to that
//! context, what a window of a folder tells the runtime and asks of it, the AI tab on an order's session and the
//! registry of the orders' sessions as the AI tabs reach it. The runtime reaches the app through the host in
//! `crate::host`.

use std::cell::OnceCell;
use std::path::Path;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use dispatch2::MainThreadBound;
use ide_factory::{OrderId, RequestId, SessionEvent};
use ide_session::{Driver, Launch, LaunchError, SessionId};
use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::workspace_host::WindowId;
use objc2::MainThreadMarker;
use objc2_app_kit::NSAlertSecondButtonReturn;
use splat_i18n::{t, tf};

pub(crate) use ide_leitstand::{
    Command, DEFAULTS, Found, Leitstand, choose_setup, confirm_setup, discard_draft, draft_context, draft_id, drafts,
    keep_file, review_files, save_draft, setup, start_draft, try_setup,
};

use crate::context::AppContext;
use crate::window::WindowController;

/// The Leitstand's runtime in the app context, with the way back to that context.
#[derive(Default)]
pub(crate) struct Runtime {
    leitstand: Leitstand,
    back: OnceCell<Back>,
}

impl Runtime {
    pub(crate) fn leitstand(&self) -> &Leitstand {
        &self.leitstand
    }

    /// The way back to the app context for work that starts now.
    #[expect(
        clippy::expect_used,
        reason = "the app delegate binds the Leitstand at startup, before any window opens"
    )]
    pub(crate) fn back(&self) -> Back {
        self.back
            .get()
            .cloned()
            .expect("the app delegate binds the Leitstand before any window opens")
    }
}

/// The way back from other threads to the app context on the main thread (E142, E143): work carries it instead of
/// looking the context up when its answer arrives. The app context keeps one for as long as the app runs, so the last
/// one never drops on another thread.
#[derive(Clone)]
pub(crate) struct Back(Arc<MainThreadBound<Weak<AppContext>>>);

impl Back {
    /// Runs `f` with the app context, on the main thread and while the app runs; the views reach the app this way
    /// without looking the context up (E143).
    pub(crate) fn with<R>(&self, f: impl FnOnce(&Rc<AppContext>) -> R) -> Option<R> {
        let mtm = MainThreadMarker::new()?;
        let cx = self.0.get(mtm).upgrade()?;
        Some(f(&cx))
    }
}

/// Binds the runtime and the way back to `cx`, which holds them, once, as the app starts.
pub(crate) fn bind(cx: &Rc<AppContext>, mtm: MainThreadMarker) {
    let runtime = cx.leitstand_runtime();
    let _ = runtime
        .back
        .set(Back(Arc::new(MainThreadBound::new(Rc::downgrade(cx), mtm))));
    let host: Weak<dyn ide_leitstand::Host> = Rc::downgrade(cx) as Weak<AppContext>;
    runtime.leitstand.bind(
        host,
        Arc::new(crate::host::LeitstandServices {
            secrets: cx.secrets().store(),
        }),
        mtm,
    );
}

/// A window shows `controller`'s folder now; a trusted folder's factory starts, or hears that it has a window.
pub(crate) fn attached(cx: &AppContext, controller: &WindowController) {
    if let Some(root) = controller.project_root()
        && controller.is_trusted()
    {
        cx.leitstand().attached(cx, &root);
    }
}

/// `controller`'s window lets its folder go, closing or showing another; without another window of the folder its
/// orders pause (E166).
pub(crate) fn folder_closed(cx: &AppContext, controller: &WindowController) {
    let Some(root) = controller.project_root() else { return };
    cx.leitstand()
        .folder_closed(cx, &root, shown_elsewhere(cx, controller, &root));
}

/// The names of the running orders of `controller`'s folder, which would pause if it lost this window: none when
/// another window shows the folder.
pub(crate) fn would_pause(cx: &AppContext, controller: &WindowController) -> Vec<String> {
    let Some(root) = controller.project_root() else {
        return Vec::new();
    };
    cx.leitstand()
        .would_pause(&root, shown_elsewhere(cx, controller, &root))
}

/// Whether `controller`'s window may close as far as orders go: none would pause, or the user agrees (E166, E56).
pub(crate) fn may_close(cx: &AppContext, controller: &WindowController, mtm: MainThreadMarker) -> bool {
    let running = would_pause(cx, controller);
    if running.is_empty() {
        return true;
    }
    Alert::new(mtm, t("Schließen, während Aufträge laufen?"))
        .warning()
        .informative(&format!(
            "{}\n{}",
            tf("Läuft noch: {}", &[&running.join(", ")]),
            t("Ohne Fenster des Ordners pausieren seine Aufträge, bis er wieder offen ist.")
        ))
        .button(t("Abbrechen"), Role::CancelOnReturn)
        .button(t("Schließen"), Role::Destructive)
        .run_modal()
        == NSAlertSecondButtonReturn
}

/// Whether another open window than `controller`'s shows `root`.
fn shown_elsewhere(cx: &AppContext, controller: &WindowController, root: &Path) -> bool {
    cx.windows().all().iter().any(|window| {
        !std::ptr::eq(&**window, controller) && !window.is_closed() && window.project_root().as_deref() == Some(root)
    })
}

/// Opens the session of the current role of `order` in `root` as an AI tab of `window`, or brings it to the front;
/// false when the order has no running session the AI tab can follow.
pub(crate) fn open_tab(cx: &AppContext, window: WindowId, root: &Path, order: &OrderId) -> bool {
    let Some(controller) = cx.windows().get(window.get()) else {
        return false;
    };
    let Some(found) = cx.leitstand().order_session(root, order) else {
        return false;
    };
    attach_tab(cx, &controller, found)
}

fn attach_tab(cx: &AppContext, controller: &WindowController, found: Found) -> bool {
    let attach = ide_ui_agent::Attach {
        session: found.id,
        badge: found.badge,
        title: found.title,
        sessions: tab_sessions(cx.back()),
    };
    ide_ui_agent::attach(controller, cx.agent(), attach).is_some()
}

/// The registry of the orders' sessions as the AI tabs reach it: for the sessions of orders and for their own Claude
/// sessions (B37b).
pub(crate) fn tab_sessions(back: Back) -> Rc<dyn ide_ui_agent::Sessions> {
    Rc::new(TabSessions(back))
}

/// The registry as the AI tabs reach it, through the way back to the app context (E143).
struct TabSessions(Back);

impl TabSessions {
    /// Hands `event` of `session` to its order's factory on the next turn of the main thread.
    fn later(&self, session: SessionId, event: SessionEvent) {
        let back = self.0.clone();
        crate::util::main_soon(move || {
            back.with(|cx| cx.leitstand().session_event(&**cx, session, event));
        });
    }
}

impl ide_ui_agent::Sessions for TabSessions {
    fn with_driver(&self, session: SessionId, f: &mut dyn FnMut(&mut Driver)) -> bool {
        (self.0)
            .with(|cx| cx.leitstand().with_session(session, |driver| f(driver)))
            .flatten()
            .is_some()
    }

    fn start(&self, launch: Launch) -> Result<SessionId, LaunchError> {
        (self.0)
            .with(|cx| cx.leitstand().start_user_session(launch))
            .unwrap_or_else(|| Err(LaunchError::Start(String::new())))
    }

    fn end(&self, session: SessionId) {
        (self.0).with(|cx| cx.leitstand().end_user_session(session));
    }

    fn intervened(&self, session: SessionId) {
        self.later(session, SessionEvent::Intervened);
    }

    fn model_switched(&self, session: SessionId, model: &str) {
        let model = model.to_string();
        self.later(session, SessionEvent::ModelSwitched { model });
    }

    fn answered(&self, session: SessionId, request: &str) {
        let request = RequestId(request.to_string());
        self.later(session, SessionEvent::Answered { request });
    }
}

/// What names the agents' models, with the login shell's environment as it is known now.
pub(crate) mod models {
    use std::path::Path;

    use ide_factory::models::Catalog;
    use ide_factory::routing::Agent;

    /// What `agent` offers for a role's entry, with the project at `root` where its settings count.
    pub(crate) fn of(agent: &Agent, root: Option<&Path>) -> Catalog {
        ide_leitstand::models::of(agent, root, crate::environment::get())
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
