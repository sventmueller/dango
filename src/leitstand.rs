//! The app's side of the Leitstand (E99): the runtime of `ide_leitstand` in the app context with the way back to that
//! context, what a window of a folder tells the runtime and asks of it, the AI tab on an order's session and the
//! registry of the orders' sessions as the AI tabs reach it. The runtime reaches the app through the host in
//! `crate::host`.

use std::path::Path;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use ide_factory::{OrderId, RequestId, SessionEvent};
use ide_factory_client::{Backend, Local, OrderTab, Server};
use ide_session::{Driver, Launch, LaunchError, Reply, SessionId};
use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::workspace_host::WindowId;
use objc2::MainThreadMarker;
use objc2_app_kit::NSAlertSecondButtonReturn;
use splat_i18n::{t, tf};

pub(crate) use ide_leitstand::DEFAULTS;

use crate::state::leitstand::{Remote, Runtime};
use crate::window::WindowController;
use crate::window::{AppContext, Back};

impl Runtime {
    /// Whether the orders run in the server, and how the app reaches them there.
    pub(crate) fn remote(&self) -> &Remote {
        &self.remote
    }
}

/// The way back for a factory of `cx`, which leads nowhere before the app bound its context.
pub(crate) fn factory_back(cx: &AppContext) -> ide_factory_client::Back {
    cx.bound().map_or_else(ide_factory_client::Back::nowhere, Into::into)
}

/// Binds the runtime to `cx`, which holds it, once, as the app starts.
pub(crate) fn bind(cx: &Rc<AppContext>, mtm: MainThreadMarker) {
    let runtime = cx.leitstand_runtime();
    let host: Weak<dyn ide_leitstand::Host> = Rc::downgrade(cx) as Weak<AppContext>;
    runtime.leitstand.bind(
        host,
        Arc::new(services::LeitstandServices {
            secrets: cx.secrets().store(),
            back: cx.back(),
        }),
        0,
        mtm,
    );
    if runtime.remote.served() {
        let back = cx.back();
        ide_core::settings::on_change(move |_, names| {
            if names.iter().any(|name| name == DEFAULTS.declared().name) {
                let back = back.clone();
                crate::util::main_soon(move || {
                    back.with(|cx| remote::send_settings(cx));
                });
            }
        });
    }
}

/// The user's defaults for orders, kept in the settings (E183).
pub(crate) fn defaults() -> ide_factory::workflow::UserDefaults {
    ide_core::settings::Settings::load_user().get(&DEFAULTS)
}

/// Keeps `defaults` as the user's; the runtime hears of the written setting and reads every folder's rules again.
pub(crate) fn set_defaults(defaults: &ide_factory::workflow::UserDefaults) {
    ide_ui_common::unsaved::kept(
        "saving the defaults of orders",
        ide_core::settings::Settings::load_user().set(&DEFAULTS, defaults),
    );
}

/// The factory of `root`, wherever its orders run: in a server where one runs them, else in the app's own runtime
/// (E520). Views and app reach a folder's orders only through this.
pub(crate) fn factory(cx: &AppContext, root: &Path) -> Box<dyn Backend> {
    let back = factory_back(cx);
    if remote::served_at(cx, root) {
        Box::new(Server::new(back, root))
    } else {
        Box::new(Local::new(back, root))
    }
}

/// A window shows `controller`'s folder now; a trusted folder's factory starts, or hears that it has a window.
pub(crate) fn attached(cx: &AppContext, controller: &WindowController) {
    let Some(root) = controller.folder().project_root() else {
        return;
    };
    // Whether a remote workspace's folder is trusted is its own machine's to say.
    if remote::is_remote(&root) || controller.folder().is_trusted() {
        factory(cx, &root).attach();
    }
}

/// The user trusts `root` now (E22): its factory starts where a window shows it.
pub(crate) fn trust_changed(cx: &AppContext, root: &Path) {
    factory(cx, root).trust_changed();
}

/// `controller`'s window lets its folder go, closing or showing another; without another window of the folder its
/// orders pause (E166).
pub(crate) fn folder_closed(cx: &AppContext, controller: &WindowController) {
    let Some(root) = controller.folder().project_root() else {
        return;
    };
    factory(cx, &root).folder_closed(shown_elsewhere(cx, controller, &root));
}

/// The names of the running orders of `controller`'s folder, which would pause if it lost this window: none when
/// another window shows the folder.
pub(crate) fn would_pause(cx: &AppContext, controller: &WindowController) -> Vec<String> {
    let Some(root) = controller.folder().project_root() else {
        return Vec::new();
    };
    factory(cx, &root).would_pause(shown_elsewhere(cx, controller, &root))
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
        !std::ptr::eq(&**window, controller)
            && !window.is_closed()
            && window.folder().project_root().as_deref() == Some(root)
    })
}

/// Opens the session of the current role of `order` in `root` as an AI tab of `window`, or brings it to the front;
/// `missed` runs where the order has no running session the AI tab can follow, later where a server runs it (E430).
pub(crate) fn open_tab(
    cx: &AppContext,
    window: WindowId,
    root: &Path,
    order: &OrderId,
    missed: impl FnOnce() + 'static,
) {
    let way = cx.bound();
    let opening = move |tab: Option<OrderTab>| {
        let Some((way, tab)) = way.zip(tab) else {
            return missed();
        };
        let mut missed = Some(missed);
        way.with(|cx| {
            if let Some(controller) = cx.windows().get(window.get())
                && let Some(missed) = missed.take()
            {
                attach_tab(cx, &controller, tab, missed);
            }
        });
        if let Some(missed) = missed {
            missed();
        }
    };
    factory(cx, root).order_tab(order, Box::new(opening));
}

fn attach_tab(cx: &AppContext, controller: &WindowController, tab: OrderTab, missed: impl FnOnce() + 'static) {
    let attach = ide_ui_agent::Attach {
        session: tab.session,
        badge: tab.badge,
        title: tab.title,
        sessions: tab.sessions,
    };
    ide_ui_agent::attach(controller, cx.agent(), attach, |tab| {
        if tab.is_none() {
            missed();
        }
    });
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
    fn command(&self, session: SessionId, command: ide_session::Command) -> Option<Reply> {
        (self.0)
            .with(|cx| {
                ide_leitstand::SessionAccess(cx.leitstand()).with_session(session, |driver| driver.apply(command))
            })
            .flatten()
    }

    fn with_local_driver(&self, session: SessionId, f: &mut dyn FnMut(&mut Driver)) -> bool {
        (self.0)
            .with(|cx| ide_leitstand::SessionAccess(cx.leitstand()).with_session(session, |driver| f(driver)))
            .flatten()
            .is_some()
    }

    fn start(&self, launch: Launch) -> Result<SessionId, LaunchError> {
        (self.0)
            .with(|cx| ide_leitstand::SessionAccess(cx.leitstand()).start_user_session(launch))
            .unwrap_or_else(|| Err(LaunchError::Start(String::new())))
    }

    fn end(&self, session: SessionId) {
        (self.0).with(|cx| ide_leitstand::SessionAccess(cx.leitstand()).end_user_session(session));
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
        ide_leitstand::models::of(
            agent,
            root,
            crate::environment::get(),
            ide_leitstand::models::told_here(),
        )
    }
}

pub(crate) mod remote;
mod services;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_without_a_factory_has_no_orders_sessions_or_tab_to_open() {
        let cx = AppContext::default();
        let root = Path::new("/no/such/folder");
        let factory = factory(&cx, root);
        assert!(factory.panel().is_none());
        assert!(!factory.loaded());
        assert!(!factory.working_in());
        assert!(factory.activity().is_empty());
        factory.stop_turn(&ide_factory::SessionKey("s1".into()));
        let missed = Rc::new(std::cell::Cell::new(false));
        let heard = Rc::clone(&missed);
        open_tab(&cx, WindowId::new(1), root, &OrderId("o1".into()), move || {
            heard.set(true)
        });
        assert!(missed.get(), "no such window");
    }
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
