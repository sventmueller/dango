//! Remote Control for a native, local Codex tab. The phone reaches Codex's shared daemon.

use std::cell::RefCell;

use ide_core::explain::Explained;
use ide_core::main_thread::main_on_run_loop;
use ide_session::{Handle, RemoteControl};
use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::workspace_host::{Notices, Trust};
use objc2::rc::Retained;
use objc2::sel;
use objc2_app_kit::{NSMenu, NSView};
use splat_i18n::{t, tf};

use crate::header::Remote;
use crate::tab::AgentTab;
use ide_ui_common::util::{main_soon, spawn};

const PAIR: isize = 10;
const END: isize = 11;

/// Remote Control of a tab's Codex session: what the tab is doing about it while Codex's shared daemon starts or moves
/// the thread there.
#[derive(Default)]
pub(crate) struct CodexRemote {
    turning: RefCell<Option<Turning>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Turning {
    On,
    Moving,
    Failed(String),
}

impl CodexRemote {
    /// A native Codex session which can run on this Mac's daemon.
    pub(crate) fn session(&self, tab: &AgentTab) -> Option<Handle> {
        if crate::remote_transcript::is_remote(tab.cwd()) {
            return None;
        }
        (tab.state.borrow().source().handle())
            .filter(|handle| handle.kind().traits().shares_server && handle.is_ready())
    }

    pub(crate) fn shown(&self, session: &Handle) -> Remote {
        match self.turning.borrow().as_ref() {
            Some(Turning::On) => Remote::Connecting,
            Some(Turning::Moving) => Remote::Moving,
            Some(Turning::Failed(why)) => Remote::Failed(why.clone()),
            None => Remote::of(&session.remote_control()),
        }
    }

    pub(crate) fn click(&self, tab: &AgentTab, session: &Handle, view: &NSView) {
        let taken = self.turning.borrow().is_none() && matches!(session.remote_control(), RemoteControl::Taken(_));
        match self.shown(session) {
            Remote::Off | Remote::Failed(_) if !tab.place.workspace().is_trusted() => tab.trust_workspace(),
            Remote::Failed(_) if taken => self.taken(tab, session),
            Remote::Off | Remote::Failed(_) => self.on(tab, session),
            Remote::Connected => crate::actions::pop_up(&self.items(tab), view),
            Remote::Hidden | Remote::Connecting | Remote::Moving => {}
        }
    }

    pub(crate) fn items(&self, tab: &AgentTab) -> Retained<NSMenu> {
        let menu = NSMenu::new(tab.mtm);
        menu.setAutoenablesItems(false);
        let action = sel!(ideAgentRemoteControlAction:);
        crate::menus::menu_item(tab, &menu, t("Handy koppeln …"), action, PAIR);
        menu.addItem(&objc2_app_kit::NSMenuItem::separatorItem(tab.mtm));
        crate::menus::menu_item(tab, &menu, t("Remote Control beenden"), action, END);
        menu
    }

    pub(crate) fn action(&self, tab: &AgentTab, session: &Handle, action: isize) {
        match action {
            PAIR => self.pair(tab, session),
            END => self.off(tab, session),
            _ => {}
        }
    }

    /// Says how to free the Mac's Remote Control from the app that holds it, as trying again fails until then.
    fn taken(&self, tab: &AgentTab, session: &Handle) {
        let answer = Alert::new(tab.mtm, t("Remote Control ist auf diesem Mac schon belegt"))
            .informative(t("Die ChatGPT-App oder ein anderer Codex-Client nutzt Remote Control auf diesem Mac, und OpenAI lässt je Mac nur eine Verbindung zu. Beende die ChatGPT-App oder schalte Remote Control dort aus; Codex verbindet sich danach von selbst."))
            .button(t("OK"), Role::Plain)
            .button(t("Erneut versuchen"), Role::Plain)
            .run_modal();
        if !first(answer) {
            self.on(tab, session);
        }
    }

    fn on(&self, tab: &AgentTab, session: &Handle) {
        crate::choices::remember(tab.identity.agent().id(), |choice| choice.remote = Some(true));
        *self.turning.borrow_mut() = Some(Turning::On);
        tab.refresh_remote();
        let session = session.clone();
        let key = tab.key;
        if let Err(why) = spawn("codex-remote", move || {
            let started = session.start_remote();
            main_soon(move || {
                if let Some(tab) = crate::get(key) {
                    tab.codex_remote.started(&tab, started);
                }
            });
        }) {
            self.started(tab, Err(why));
        }
    }

    fn started(&self, tab: &AgentTab, started: Result<(), Explained>) {
        let moving =
            tab.place.workspace().is_trusted() && self.session(tab).is_some_and(|session| !session.shares_remote());
        *self.turning.borrow_mut() = match started {
            Err(why) => Some(Turning::Failed(why.0)),
            Ok(()) if moving => Some(Turning::Moving),
            Ok(()) => None,
        };
        tab.refresh_remote();
        self.move_if_idle(tab);
    }

    /// Changes transport once the current turn and its approvals have ended, preserving the Codex thread.
    pub(crate) fn move_if_idle(&self, tab: &AgentTab) {
        if self.turning.borrow().as_ref() != Some(&Turning::Moving) || tab.state.borrow().running() {
            return;
        }
        self.turning.borrow_mut().take();
        if tab.place.workspace().is_trusted() && self.session(tab).is_some() {
            tab.launcher.start(tab);
        } else {
            tab.refresh_remote();
        }
    }

    pub(crate) fn heard(&self) {
        if matches!(self.turning.borrow().as_ref(), Some(Turning::Failed(_))) {
            self.turning.borrow_mut().take();
        }
    }

    fn off(&self, tab: &AgentTab, session: &Handle) {
        crate::choices::remember(tab.identity.agent().id(), |choice| choice.remote = Some(false));
        let key = tab.key;
        session.disable_remote(move |why| {
            main_soon(move || {
                if let Some(tab) = crate::get(key) {
                    *tab.codex_remote.turning.borrow_mut() = Some(Turning::Failed(why));
                    tab.refresh_remote();
                }
            });
        });
    }

    fn pair(&self, tab: &AgentTab, session: &Handle) {
        let session = session.clone();
        let key = tab.key;
        if let Err(why) = spawn("codex-pair", move || {
            let paired = session.pair_phone();
            main_on_run_loop(move || {
                if let Some(tab) = crate::get(key) {
                    let alert = match paired {
                        Ok(pairing) => Alert::new(tab.mtm, t("Handy koppeln")).informative(&tf(
                            "Gib den Code {} in Codex auf dem Handy ein. Er gilt bis {}.",
                            &[&pairing.code, &crate::format::time_of_day(pairing.expires)],
                        )),
                        Err(why) => Alert::new(tab.mtm, t("Koppeln fehlgeschlagen")).informative(&why.text),
                    };
                    alert.run_modal();
                }
            });
        }) {
            tab.place.workspace().show_notice(&why.0);
        }
    }
}
