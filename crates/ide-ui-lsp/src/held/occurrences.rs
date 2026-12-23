//! The marked places of the symbol at the caret.

use std::ops::Range;
use std::time::Instant;

use ide_document::Revision;
use ide_lsp::Ticket;

/// The places marked in an editor.
pub(crate) struct Shown {
    pub(crate) revision: Revision,
    /// UTF-16 ranges, each with whether the symbol is written there.
    pub(crate) places: Vec<(Range<usize>, bool)>,
}

/// What the marks of one editor are doing.
#[derive(Default)]
pub(crate) struct State {
    /// Counts caret moves and edits, so that an answer to an older question is dropped.
    pub(crate) asked: u64,
    pub(crate) ticket: Option<Ticket>,
    /// When the caret will have rested long enough, while a timer waits for it.
    pub(crate) rest_until: Option<Instant>,
    pub(crate) shown: Option<Shown>,
}
