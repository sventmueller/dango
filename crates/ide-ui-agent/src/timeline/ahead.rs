//! The work a timeline puts off to the main thread's next turn: telling the table of corrected heights, and building
//! the cards next to the screen ahead, one a frame.

use std::cell::Cell;

use ide_ui_common::util::FlagGuard;

/// How many rows beyond each edge of the screen get their cards built ahead.
pub(super) const AHEAD: usize = 8;

#[derive(Default)]
pub(super) struct Deferred {
    /// A turn is asked for.
    asked: Cell<bool>,
    /// The turn also builds a card ahead.
    ahead: Cell<bool>,
    /// A card is being built ahead, which asks for no other one.
    building: Cell<bool>,
}

impl Deferred {
    /// Whether the caller has to ask for the turn, as none is on its way.
    pub(super) fn ask(&self) -> bool {
        !self.asked.replace(true)
    }

    /// Has the next turn build a card ahead too.
    pub(super) fn want_ahead(&self) {
        self.ahead.set(true);
    }

    /// The turn came.
    pub(super) fn came(&self) {
        self.asked.set(false);
    }

    /// Whether the turn that came has to build a card ahead, once.
    pub(super) fn take_ahead(&self) -> bool {
        self.ahead.replace(false)
    }

    #[cfg(feature = "selftest")]
    pub(super) fn is_asked(&self) -> bool {
        self.asked.get()
    }

    pub(super) fn is_building(&self) -> bool {
        self.building.get()
    }

    /// A card is built ahead while the guard lives.
    pub(super) fn building(&self) -> FlagGuard<'_> {
        FlagGuard::raise(&self.building)
    }
}

/// The rows next to a screen that shows `shown` rows from `first` on, the nearest first, below before above.
pub(super) fn nearest(first: usize, shown: usize) -> impl Iterator<Item = usize> {
    let end = first + shown;
    let above = (first.saturating_sub(AHEAD)..first).rev().map(Some);
    (end..end + AHEAD)
        .map(Some)
        .zip(above.chain(std::iter::repeat(None)))
        .flat_map(|(below, above)| [below, above])
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_next_to_the_screen_come_nearest_first() {
        let rows: Vec<usize> = nearest(2, 3).collect();
        assert_eq!(rows[..5], [5, 1, 6, 0, 7], "above ends at the first row");
        assert_eq!(rows.len(), AHEAD + 2);
        assert_eq!(nearest(20, 1).count(), 2 * AHEAD);
    }

    #[test]
    fn one_turn_is_asked_for_and_builds_ahead_once() {
        let deferred = Deferred::default();
        assert!(deferred.ask());
        deferred.want_ahead();
        assert!(!deferred.ask(), "a turn is on its way");
        deferred.came();
        assert!(deferred.take_ahead());
        assert!(!deferred.take_ahead());
        assert!(deferred.ask());
    }
}
