//! The tabs a server keeps (docs/phase-30.md, E442): a thread asked for opens under its tab once the server lists it,
//! a stopped tab opens to be started again by a prompt, and a tab in an untrusted folder says why nothing runs in it.

use ide_companion::{Kind, Session};
use objc2::{ClassType, DefinedClass};
use splat_i18n::{t, tf};

use super::SessionsController;
use crate::appearance::agent_name;
use crate::screen;
use crate::sessions_model::board::Tap;

impl SessionsController {
    /// Opens what the row of `session` shows, or says why it does not open.
    pub(super) fn tapped(&self, session: &Session) {
        let tap = self.ivars().board.borrow_mut().tap(session);
        match tap {
            Some(Tap::Open(session)) => self.push(&session, true),
            Some(Tap::Unopened(row)) => self.tapped_failed(&row),
            Some(Tap::Locked(session)) => self.explain_locked(&session),
            None => {}
        }
    }

    /// Opens `session`, the thread of the row the user tapped while it waited, unless another screen came to the front
    /// since.
    pub(super) fn open_wanted(&self, session: Option<Session>) {
        let on_top = (self.navigationController())
            .and_then(|navigation| navigation.topViewController())
            .is_some_and(|top| top.downcast_ref::<Self>().is_some_and(|top| std::ptr::eq(top, self)));
        if let Some(session) = session.filter(|_| on_top) {
            self.push(&session, true);
        }
    }

    /// Row `id`'s command was carried out: the tab it stood for shows as itself.
    pub(super) fn opened(&self, id: &str) {
        let wanted = self.ivars().board.borrow_mut().opened(id);
        self.redraw();
        self.open_wanted(wanted);
    }

    /// Whether the server of `workspace` trusts its folder when the iPhone asks.
    pub(super) fn can_trust(&self, workspace: &str) -> bool {
        self.ivars().servers.can_trust(workspace)
    }

    /// Whether the server of `workspace` says it can `what`, one of [`ide_companion::SERVER_CAN`].
    pub(super) fn server_can(&self, workspace: &str, what: &str) -> bool {
        self.ivars().servers.server_can(workspace, what)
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
                    crate::create::ask_trust(this.as_super().as_super(), &workspace, demo);
                }
            },
        );
    }
}
