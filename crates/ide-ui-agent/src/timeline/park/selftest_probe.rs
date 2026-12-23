//! The self-test's hooks of `park.rs`.

use super::*;

impl Timeline {
    /// Lets go of the cards as if the timeline had stayed out of view long enough.
    pub(crate) fn park_now(&self) {
        self.park();
    }

    /// Builds the cards again where no window shows, as behind a locked screen, when the timeline is in front; whether
    /// it had to.
    pub(crate) fn show_unseen(&self) -> bool {
        let unseen = self.screen.is_visible() && !self.screen.on_display();
        if unseen {
            self.show_parked();
        }
        unseen
    }

    /// How many cards hold a version of their entry the thread replaced since, which counts twice (E327).
    pub(crate) fn stale_cards(&self) -> usize {
        let thread = self.entries.borrow().thread().clone();
        self.stock.stale(|id| {
            let (lane, index) = thread.place(id)?;
            thread.entries(lane).get(index).cloned()
        })
    }

    /// How many rows the table shows, none while the timeline let go of its cards.
    pub(crate) fn rows_in_table(&self) -> usize {
        usize::try_from(self.table.numberOfRows()).unwrap_or(0)
    }
}
