//! What a tab keeps to start its session.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// How the tab starts its session: in the app's registry, on its agent's path, and again once its turn ended where
/// something the session only takes at its start changed meanwhile.
pub(crate) struct Launcher {
    pub(crate) sessions: Option<Rc<dyn crate::Sessions>>,
    /// The Claude account the session that started last runs with.
    pub(crate) account: RefCell<String>,
    /// Whether the session starts again as the running turn ends.
    pub(crate) after_turn: Cell<bool>,
}

impl Launcher {
    pub(crate) fn new(sessions: Option<Rc<dyn crate::Sessions>>) -> Launcher {
        Launcher {
            sessions,
            account: RefCell::new(ide_session::accounts::OWN.into()),
            after_turn: Cell::new(false),
        }
    }

    /// The Claude account the tab's session runs with.
    pub(crate) fn account(&self) -> String {
        self.account.borrow().clone()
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
