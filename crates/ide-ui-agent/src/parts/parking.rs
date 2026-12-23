//! What a tab keeps of a session that rests: released, asleep in its server, or not started yet.

use std::cell::{Cell, RefCell};

use ide_agent_host::parking::Quiet;
use ide_process::ProcessId;

/// Whether a tab released its idle Claude CLI or waits to start it, and since when it is out of view.
#[derive(Default)]
pub(crate) struct Parking {
    pub(crate) hidden: Cell<Quiet>,
    pub(crate) process: Cell<Option<ProcessId>>,
    /// Whether the tab ended its resting session in the server, which has no process here (E291).
    pub(crate) released: Cell<bool>,
    /// Whether a restored tab waits to start its CLI until it comes to the front or gets a prompt.
    pub(crate) deferred: Cell<bool>,
    pub(crate) watching: Cell<bool>,
    pub(crate) waking: Cell<bool>,
    /// Whether the tab's session was lost as its server no longer runs it, as after the server started again, so the
    /// tab starts it again as the server's tab and joins it once the server runs that tab (F1).
    pub(crate) lost: Cell<bool>,
    /// The session the tab rests on while it sleeps in its server (E453).
    pub(crate) asleep: RefCell<Option<crate::Sleeper>>,
}

impl Parking {
    /// The tab is in view, or its session ended: the time out of view starts anew.
    pub(crate) fn seen(&self) {
        self.hidden.take();
    }

    /// Whether the session waits to start: parked, or restored and not yet started.
    pub(crate) fn waits(&self) -> bool {
        self.deferred.get() || self.is_parked()
    }

    /// Whether the tab released its CLI, here or in the server.
    pub(crate) fn is_parked(&self) -> bool {
        self.process.get().is_some() || self.released.get()
    }

    /// The tab's session is to start: a restored tab no longer waits for it.
    pub(crate) fn undefer(&self) {
        self.deferred.set(false);
        self.asleep.take();
    }

    /// The tab's session starts: its released CLI is forgotten.
    pub(crate) fn unpark(&self) {
        self.process.take();
        self.released.set(false);
        self.lost.set(false);
    }

    /// Has a tab whose remote workspace's connection went away start its CLI only once it is back.
    pub(crate) fn defer(&self) {
        self.deferred.set(true);
    }
}
