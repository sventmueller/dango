//! The tabs a server keeps (docs/phase-30.md, E442): a thread asked for opens under its tab once the server lists it,
//! a stopped tab opens to be started again by a prompt, and a tab in an untrusted folder says why nothing runs in it.

use ide_companion::{Kind, Session, Status};
use objc2::{ClassType, DefinedClass};
use splat_i18n::{t, tf};

use super::SessionsController;
use crate::appearance::agent_name;
use crate::pending::MARK;
use crate::screen;
use crate::tab_state::{self, Standing};
use crate::workspaces::WorkspacesController;

impl SessionsController {
    /// Opens what the row of `session` shows, or says why it does not open.
    pub(super) fn tapped(&self, session: &Session) {
        if session.id.starts_with(MARK) {
            return self.tapped_placeholder(session);
        }
        match tab_state::of(session, self.ivars().runs.get()) {
            Standing::Locked => self.explain_locked(session),
            standing if opens_at(session, standing) => self.push(session, true),
            _ => {}
        }
    }

    /// A thread asked for opens under its server tab once that is listed, else as soon as it is; a row that failed
    /// says why.
    fn tapped_placeholder(&self, session: &Session) {
        if session.status == Status::Failed {
            return self.tapped_failed(&session.id);
        }
        let bound = (self.ivars().pending.borrow().bound(&session.id)).map(str::to_owned);
        match bound.and_then(|id| self.listed_session(&id)) {
            Some(listed) => self.push(&listed, true),
            None => *self.ivars().wanted.borrow_mut() = Some(session.id.clone()),
        }
    }

    /// Opens the thread of the row the user tapped while it waited, once `found` names its session.
    pub(super) fn open_wanted(&self, found: &[(String, String)]) {
        let Some(wanted) = self.ivars().wanted.borrow().clone() else {
            return;
        };
        let Some((_, id)) = found.iter().find(|(row, _)| *row == wanted) else {
            return;
        };
        *self.ivars().wanted.borrow_mut() = None;
        let on_top = (self.navigationController())
            .and_then(|navigation| navigation.topViewController())
            .is_some_and(|top| top.downcast_ref::<Self>().is_some_and(|top| std::ptr::eq(top, self)));
        if let Some(session) = self.listed_session(id).filter(|_| on_top) {
            self.push(&session, true);
        }
    }

    /// Row `id`'s command was carried out: the tab it stood for shows as itself.
    pub(crate) fn opened(&self, id: &str) {
        self.ivars().pending.borrow_mut().answered(id);
        let found = (self.ivars().pending.borrow_mut()).settle(&self.ivars().listed.borrow());
        self.redraw();
        self.open_wanted(&found);
    }

    fn listed_session(&self, id: &str) -> Option<Session> {
        self.ivars().listed.borrow().iter().find(|s| s.id == id).cloned()
    }

    /// Whether the server of `workspace` trusts its folder when the iPhone asks.
    pub(crate) fn can_trust(&self, workspace: &str) -> bool {
        self.asks_list(|list| list.can_trust(workspace))
    }

    /// Whether the server of `workspace` says it can `what`, one of [`ide_companion::SERVER_CAN`].
    pub(super) fn server_can(&self, workspace: &str, what: &str) -> bool {
        self.asks_list(|list| list.server_can(workspace, what))
    }

    /// What the list of workspaces this screen was opened from says to `asked`; `false` without one.
    fn asks_list(&self, asked: impl Fn(&WorkspacesController) -> bool) -> bool {
        (self.navigationController())
            .and_then(|navigation| navigation.viewControllers().firstObject())
            .is_some_and(|root| root.downcast_ref::<WorkspacesController>().is_some_and(asked))
    }

    /// Says that nothing starts in `session` while its folder is not trusted, offering to trust it where its server
    /// can.
    fn explain_locked(&self, session: &Session) {
        let message = match (session.kind, session.agent.as_deref()) {
            (Kind::Agent, Some(agent)) => tf(
                "{} startet nur in einem vertrauten Arbeitsbereich.",
                &[&agent_name(agent)],
            ),
            _ => t("Aufträge und Terminals gibt es nur in Ordnern, denen du vertraust.").to_owned(),
        };
        let workspace = self.ivars().workspace.clone();
        let trusts = self.can_trust(&workspace.id);
        let from = self.as_super().as_super();
        if !trusts {
            return screen::alert(from, t("Ordner nicht vertraut"), &message);
        }
        let weak = objc2::rc::Weak::from(self);
        let demo = self.ivars().demo;
        screen::confirm(
            from,
            t("Ordner nicht vertraut"),
            &message,
            t("Ordner vertrauen"),
            false,
            move || {
                if let Some(this) = weak.load() {
                    crate::workspaces::manage::ask_trust(this.as_super().as_super(), &workspace, demo);
                }
            },
        );
    }
}

/// Whether the row of `session`, standing as `standing`, opens a screen: a stopped terminal has none to show.
pub(super) fn opens_at(session: &Session, standing: Standing) -> bool {
    match standing {
        Standing::Runs => true,
        Standing::Stopped => session.kind != Kind::Terminal,
        Standing::Locked => false,
    }
}
