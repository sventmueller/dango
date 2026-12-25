//! What a tab keeps of a session that rests: released, asleep in its server, or not started yet.

use std::cell::{Cell, RefCell};

use ide_agent_host::parking::Quiet;
use ide_ui_agent_model::resting::Resting;

/// Whether a tab released its idle Claude CLI or waits to start it, and since when it is out of view.
#[derive(Default)]
pub(crate) struct Parking {
    pub(crate) hidden: Cell<Quiet>,
    pub(crate) watching: Cell<bool>,
    pub(crate) waking: Cell<bool>,
    pub(crate) resting: RefCell<Resting>,
}

impl Parking {
    /// The tab is in view, or its session ended: the time out of view starts anew.
    pub(crate) fn seen(&self) {
        self.hidden.take();
    }

    /// Whether the session waits to start: parked, or restored and not yet started.
    pub(crate) fn waits(&self) -> bool {
        self.is_deferred() || self.is_parked()
    }

    /// Whether the tab released its CLI, here or in the server.
    pub(crate) fn is_parked(&self) -> bool {
        self.resting.borrow().is_parked()
    }

    pub(crate) fn is_deferred(&self) -> bool {
        self.resting.borrow().is_deferred()
    }

    pub(crate) fn is_asleep(&self) -> bool {
        self.resting.borrow().sleeper().is_some()
    }

    /// Has a tab whose remote workspace's connection went away start its CLI only once it is back.
    pub(crate) fn defer(&self) {
        self.resting.borrow_mut().defer();
    }
}
