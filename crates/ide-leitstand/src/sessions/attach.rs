//! The AI tab on an order's session (B37b, E184): the session of the order's current role opens as an AI tab that
//! follows its feed in the shared registry, which the app attaches; what the user does there reaches the order's
//! factory as an intervention, a model switch or an answer, each on the next turn of the main thread, so no factory
//! step runs inside the tab's own call. Closing the tab ends its feed, never the session. A normal Claude tab starts
//! its own session in the same registry; no order links it, so the factory never hears of it, and it ends with its
//! tab.

use std::path::Path;

use ide_factory::{InputKind, OrderId, SessionEvent};
use ide_session::{Driver, Launch, LaunchError, PathKind, SessionId};
use splat_i18n::tf;

use super::Sessions;
use crate::{Host, Leitstand};

#[cfg(feature = "selftest")]
mod selftest_probe;

/// An order's session as its AI tab shows it.
#[derive(Debug, Clone)]
pub struct Found {
    /// The session.
    pub id: SessionId,
    /// What the tab's badge says: the order and the role.
    pub badge: String,
    /// The order's title.
    pub title: String,
}

impl Sessions {
    fn driver_of(&mut self, id: SessionId) -> Option<&mut Driver> {
        self.registry.as_mut()?.get_mut(id)
    }

    /// Session `id` as its AI tab shows it, while it runs on a path the tab follows: Claude, and the scripted
    /// session of the self-test.
    fn found(&self, id: SessionId) -> Option<Found> {
        let link = self.links.get(&id)?;
        let driver = self.registry.as_ref()?.get(id)?;
        if driver.is_ended() || !matches!(driver.kind(), PathKind::Claude | PathKind::Scripted) {
            return None;
        }
        Some(Found {
            id,
            badge: tf("Auftrag {} · {}", &[&link.title, crate::model::words::role(link.role)]),
            title: link.title.clone(),
        })
    }
}

impl Leitstand {
    /// The running session of the current role of `order` in `root`, on a path the AI tab follows.
    pub fn order_session(&self, root: &Path, order: &OrderId) -> Option<Found> {
        let key = self
            .with_order(root, order, |o| o.current().map(|slot| slot.session().clone()))
            .flatten()?;
        let sessions = self.sessions.borrow();
        sessions.find(&key).and_then(|id| sessions.found(id))
    }

    /// Hands the factory of session `id`'s order `event` of that session.
    pub fn session_event(&self, cx: &dyn Host, id: SessionId, event: SessionEvent) {
        let target = {
            let sessions = self.sessions.borrow();
            let Some(link) = sessions.links.get(&id) else { return };
            if let SessionEvent::Answered { request } = &event
                && !link.requests.contains_key(&request.0)
            {
                return;
            }
            (link.root.clone(), link.order.clone(), link.key.clone())
        };
        let (root, order, key) = target;
        self.input(cx, &root, InputKind::Session(order, key, event));
    }

    /// The AI tabs on session `id` take what its driver published for them, after its flush; on a session the
    /// registry let go they show it ended.
    pub(super) fn views_fed(&self, cx: &dyn Host, id: SessionId) {
        cx.session_fed(id);
    }
}

/// The registry of the orders' sessions as the AI tabs and the activity view reach it, apart from the orders: the
/// user's own sessions there, the drivers by id, and which sessions work now.
#[derive(Clone, Copy)]
pub struct SessionAccess<'a>(pub &'a Leitstand);

impl SessionAccess<'_> {
    /// What `f` gives of the driver of session `id`, while the registry holds it.
    pub fn with_session<R>(self, id: SessionId, f: impl FnOnce(&mut Driver) -> R) -> Option<R> {
        self.0.sessions.borrow_mut().driver_of(id).map(f)
    }

    /// Starts the user's session `launch` describes, which an AI tab runs, in the registry of the orders' sessions;
    /// no order links it, so the factory never hears of it.
    pub fn start_user_session(self, launch: Launch) -> Result<SessionId, LaunchError> {
        let rule = launch.rule();
        let mut sessions = self.0.sessions.borrow_mut();
        sessions.registry(&self.0.back()).start(launch, rule)
    }

    /// Ends the user's session `id` and lets it go; an order's session is left to its order.
    pub fn end_user_session(self, id: SessionId) {
        let mut sessions = self.0.sessions.borrow_mut();
        if sessions.links.contains_key(&id) {
            return;
        }
        if let Some(registry) = sessions.registry.as_mut() {
            registry.remove(id);
        }
    }

    /// Whether a session of an order works in `folder` or below it, such as its worktree.
    pub fn working_in(self, folder: &Path) -> bool {
        self.0.sessions.borrow().works_in(folder)
    }

    /// The sessions of `root`'s orders that work now, for the activity view: name, role and key.
    pub fn activity(self, root: &Path) -> Vec<(String, ide_factory::Role, ide_factory::SessionKey)> {
        (self.0.sessions.borrow().working().into_iter())
            .filter(|link| link.root == root)
            .map(|link| (crate::order_name(&link.title), link.role, link.key.clone()))
            .collect()
    }

    /// Stops the turn of the order's session `key`, from the activity view; the order then waits for the user.
    pub fn stop_turn(self, key: &ide_factory::SessionKey) {
        if let Some(driver) = self.0.sessions.borrow_mut().driver(key) {
            driver.stop_turn();
        }
    }
}
