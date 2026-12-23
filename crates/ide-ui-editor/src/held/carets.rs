//! The carets and selections of an editor beyond the first.

use std::ops::Range;

/// The carets and selections beyond NSTextView's own.
#[derive(Debug, Default)]
pub(crate) struct Carets {
    /// In UTF-16 code units, sorted, apart from the view's selection.
    pub(crate) extra: Vec<Range<usize>>,
    /// While an operation runs at every caret: where each caret ended so far, by its place in document order.
    pub(crate) done: Vec<(usize, Range<usize>)>,
    pub(crate) replaying: bool,
    /// Set while this module moves the view's selection, which then does not count as the user's.
    pub(crate) selecting: bool,
    /// Set while the marked text is committed at the view's caret alone, before the typed text goes in at each.
    pub(crate) committing: bool,
    /// Set while what is typed at every caret gathers in one undo group of its own.
    pub(crate) typing: bool,
}
