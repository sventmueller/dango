//! What a tab keeps to draw the user's attention.

use std::cell::Cell;

use ide_agent_host::finish::Cycle;

/// Whether a turn ended while the user looked elsewhere, until the tab comes to the front, and the running times a
/// shown tab advances.
#[derive(Default)]
pub(crate) struct Attention {
    /// A turn ended while the user looked elsewhere.
    pub(crate) wanted: Cell<bool>,
    pub(crate) cycle: Cell<Cycle>,
    /// How often the session finished, the decision the iPhone's notice follows (E285).
    pub(crate) finished: Cell<u64>,
    pub(crate) ticking: Cell<bool>,
}

impl Attention {
    pub(crate) fn wanted(&self) -> bool {
        self.wanted.get()
    }

    /// How often the session finished since the tab opened.
    pub(crate) fn finished(&self) -> u64 {
        self.finished.get()
    }

    /// The user saw the tab; whether it wanted their attention.
    pub(crate) fn seen(&self) -> bool {
        self.wanted.replace(false)
    }
}
