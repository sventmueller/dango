//! What a tab keeps to write its outbox.

use std::cell::{Cell, RefCell};

use ide_core::lane::InOrder;

use crate::model::keeping::Keeping;

/// The tab's outbox file as the tab writes it.
pub(crate) struct OutboxFile {
    pub(crate) keeping: RefCell<Keeping>,
    /// The writes, one after the other, and never refused: a prompt waits for its own.
    pub(crate) writes: InOrder,
    pub(crate) draft_due: Cell<bool>,
    /// How often the file could not be read.
    pub(crate) unread: Cell<u32>,
}

impl Default for OutboxFile {
    fn default() -> OutboxFile {
        OutboxFile {
            keeping: RefCell::default(),
            writes: InOrder::new(&ide_core::lane::UPKEEP),
            draft_due: Cell::default(),
            unread: Cell::default(),
        }
    }
}

impl OutboxFile {
    pub(crate) fn wrote(&self, number: u64, kept: bool) {
        let waited = self.keeping.borrow_mut().wrote(number, kept);
        for done in waited {
            done(kept);
        }
    }
}
