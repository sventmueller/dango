//! Growing the selection to the syntax node around it, and shrinking it back through the selections it grew from.

use std::ops::Range;

use ide_document::Text;
use tree_sitter::Tree;

use crate::structure::utf16;

/// The smallest node of `tree`, a parse of `text`, that holds the UTF-16 range `selection` and is larger, as a UTF-16
/// range; `None` when the whole text is selected or the range names no place in it.
pub(crate) fn grow(tree: &Tree, text: &Text, selection: Range<usize>) -> Option<Range<usize>> {
    let start = text.utf16_to_byte(selection.start).ok()?;
    let end = text.utf16_to_byte(selection.end).ok()?;
    let mut node = tree.root_node().descendant_for_byte_range(start, end)?;
    loop {
        let range = node.byte_range();
        if range.start <= start && end <= range.end && range.len() > end - start {
            return Some(utf16(text, range.start)..utf16(text, range.end));
        }
        node = node.parent()?;
    }
}

/// The selections a growth went through, to shrink back along them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Growth {
    /// The selections from the first to the one made last, in UTF-16 code units.
    steps: Vec<Range<usize>>,
}

impl Growth {
    /// The selection `from` grew to `to`; a selection other than the last one grown starts a new history.
    pub(crate) fn grew(&mut self, from: Range<usize>, to: Range<usize>) {
        if self.steps.last() != Some(&from) {
            self.steps = vec![from];
        }
        self.steps.push(to);
    }

    /// The selection before `current`, if `current` is the last one grown.
    pub(crate) fn shrink(&mut self, current: &Range<usize>) -> Option<Range<usize>> {
        if self.steps.last() != Some(current) || self.steps.len() < 2 {
            self.steps.clear();
            return None;
        }
        self.steps.pop();
        self.steps.last().cloned()
    }

    /// Forgets the history, whose ranges an edit moved.
    pub(crate) fn clear(&mut self) {
        self.steps.clear();
    }
}
