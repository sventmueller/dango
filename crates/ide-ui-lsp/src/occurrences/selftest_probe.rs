//! What the self-test reads of the marks of `occurrences.rs` (E370).

use std::ops::Range;

use crate::editor::Editor;

/// The places of the symbol at the caret `view` marks, as UTF-16 ranges, each with whether it is written there.
pub fn occurrences_shown(view: &dyn Editor) -> Vec<(Range<usize>, bool)> {
    (view.lsp().borrow().occurrences.shown.as_ref()).map_or_else(Vec::new, |shown| shown.places.clone())
}
