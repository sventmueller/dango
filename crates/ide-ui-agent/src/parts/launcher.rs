//! What a tab keeps to start its session.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use ide_session::accounts::{Harness, OWN};
use ide_thread::RateLimit;

/// How the tab starts its session: in the app's registry, on its agent's path, and again once its turn ended where
/// something the session only takes at its start changed meanwhile.
pub(crate) struct Launcher {
    pub(crate) sessions: Option<Rc<dyn crate::Sessions>>,
    /// The Claude account the session that started last runs with.
    pub(crate) account: RefCell<String>,
    /// The plan's limits as the thread had them when the session started, which may be another account's.
    pub(crate) limits: RefCell<Vec<RateLimit>>,
    /// The account of this Mac's agent the session that started last runs with; none where none is switched.
    pub(crate) runs_with: RefCell<Option<(Harness, String)>>,
    /// Whether the session starts again as the running turn ends.
    pub(crate) after_turn: Cell<bool>,
    /// Whether the session that started last was launched without the user's trust in its folder.
    pub(crate) restricted: Cell<bool>,
    /// Whether the session is being stopped for another agent that takes over, so no other account goes on with it
    /// and what the user sends waits for that agent.
    pub(crate) yields: Cell<bool>,
    /// While the tab waits for the hand-over it begins with: why that takes long, empty until it does. Until then its
    /// session does not start and what the user sends waits.
    pub(crate) awaits: RefCell<Option<String>>,
    /// The launch that is out in the registry, until its outcome came.
    pub(crate) out: RefCell<Weak<()>>,
}

impl Launcher {
    pub(crate) fn new(sessions: Option<Rc<dyn crate::Sessions>>) -> Launcher {
        Launcher {
            sessions,
            account: RefCell::new(ide_session::accounts::OWN.into()),
            limits: RefCell::default(),
            runs_with: RefCell::default(),
            after_turn: Cell::new(false),
            restricted: Cell::new(false),
            yields: Cell::new(false),
            awaits: RefCell::default(),
            out: RefCell::default(),
        }
    }

    /// The Claude account the tab's session runs with.
    pub(crate) fn account(&self) -> String {
        self.account.borrow().clone()
    }

    /// Notes that the session starts with `chosen`, the agent's own account where none is, and the `limits` its
    /// thread has so far; `harness` is none where the session runs with no account of this Mac.
    pub(crate) fn starts_with(
        &self,
        harness: Option<Harness>,
        chosen: Option<&ide_session::accounts::Chosen>,
        limits: &[RateLimit],
    ) {
        let id = chosen.map_or_else(|| OWN.to_owned(), |chosen| chosen.account.id.clone());
        *self.runs_with.borrow_mut() = harness.map(|harness| (harness, id));
        *self.limits.borrow_mut() = limits.to_vec();
    }

    /// Whether what the user sends waits, as another agent takes over or this one did not get the thread yet.
    pub(crate) fn holds_back(&self) -> bool {
        self.yields.get() || self.awaits.borrow().is_some()
    }

    pub(crate) fn sessions(&self) -> Option<&Rc<dyn crate::Sessions>> {
        self.sessions.as_ref()
    }

    /// Has the session start again once the running turn ended.
    pub(crate) fn restart_after_turn(&self) {
        self.after_turn.set(true);
    }

    #[cfg(feature = "own-agent")]
    pub(crate) fn restarts_after_turn(&self) -> bool {
        self.after_turn.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_holds_messages_back_until_its_hand_over_came() {
        let launcher = Launcher::new(None);
        assert!(!launcher.holds_back());
        launcher.awaits.replace(Some(String::new()));
        assert!(launcher.holds_back(), "also while nothing went wrong yet");
        launcher.awaits.replace(None);
        launcher.yields.set(true);
        assert!(launcher.holds_back());
    }
}
