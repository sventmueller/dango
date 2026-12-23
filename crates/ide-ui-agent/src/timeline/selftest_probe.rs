//! The self-test's hooks of `timeline.rs`.

use super::Timeline;

impl Timeline {
    /// How many cards were built so far.
    pub(crate) fn built(&self) -> usize {
        self.stock.built()
    }

    /// Whether the table knows the height of every card.
    pub(crate) fn is_settled(&self) -> bool {
        self.heights.borrow().is_settled()
    }

    /// The row of entry `id`.
    pub(crate) fn row_of(&self, id: u64) -> Option<usize> {
        self.entries.borrow().row_of_number(id)
    }

    /// Whether the timeline stands still: no height correction or glide pending, and at its end while it follows it.
    pub(crate) fn at_rest(&self) -> bool {
        !self.deferred.is_asked() && self.is_settled() && self.screen.at_rest()
    }

    /// Whether the view shows the end of the timeline.
    pub(crate) fn is_at_bottom(&self) -> bool {
        self.screen.is_at_bottom()
    }
}
