//! The symbols of a document around the cursor.

use std::ops::Range;

use super::blocks::Ranged;

/// A symbol of the document and where it is, in UTF-16 code units.
#[derive(Debug, Clone)]
pub(crate) struct Crumb {
    pub(crate) range: Range<usize>,
    /// Where the symbol's name starts, the line a sticky header shows.
    pub(crate) head: Range<usize>,
    pub(crate) name: String,
}

impl Ranged for Crumb {
    fn range(&self) -> &Range<usize> {
        &self.range
    }

    fn each_range(&mut self, mut f: impl FnMut(&mut Range<usize>)) {
        f(&mut self.range);
        f(&mut self.head);
    }

    fn span(&self) -> (usize, usize) {
        (self.range.start.min(self.head.start), self.range.end.max(self.head.end))
    }
}
