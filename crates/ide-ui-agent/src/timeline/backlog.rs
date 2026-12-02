//! What a hidden timeline holds back until it shows again: that it has to catch up, whether it followed the end
//! when it fell behind, which rows' cards changed meanwhile, and, while it let go of its rows out of view, where it
//! was scrolled to.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;

pub(super) struct Backlog {
    waiting: Cell<bool>,
    follows: Cell<bool>,
    /// `None` once a change other than an append means rebuilding every card in view.
    rows: RefCell<Option<BTreeSet<usize>>>,
    parked_at: Cell<Option<f64>>,
}

impl Default for Backlog {
    fn default() -> Backlog {
        Backlog {
            waiting: Cell::new(false),
            follows: Cell::new(false),
            rows: RefCell::new(Some(BTreeSet::new())),
            parked_at: Cell::new(None),
        }
    }
}

impl Backlog {
    /// Notes that the timeline has to catch up; `following` counts only when it first falls behind.
    pub(super) fn hold(&self, following: bool) {
        if !self.waiting.replace(true) {
            self.follows.set(following);
        }
    }

    /// Notes that every card in view is to be built anew.
    pub(super) fn lose_rows(&self) {
        *self.rows.borrow_mut() = None;
    }

    /// Notes that the card of `row` changed.
    pub(super) fn note(&self, row: usize) {
        if let Some(rows) = self.rows.borrow_mut().as_mut() {
            rows.insert(row);
        }
    }

    /// Whether the timeline has to catch up.
    pub(super) fn is_waiting(&self) -> bool {
        self.waiting.get()
    }

    /// Whether it followed the end when it fell behind.
    pub(super) fn follows(&self) -> bool {
        self.follows.get()
    }

    /// The rows whose cards changed, or `None` for every card in view, as the timeline catches up.
    pub(super) fn take(&self) -> Option<BTreeSet<usize>> {
        self.waiting.set(false);
        self.rows.replace(Some(BTreeSet::new()))
    }

    /// Notes that the table let go of its rows, scrolled to `at`.
    pub(super) fn park(&self, at: f64) {
        self.parked_at.set(Some(at));
    }

    /// Whether the table let go of its rows.
    pub(super) fn is_parked(&self) -> bool {
        self.parked_at.get().is_some()
    }

    /// Takes the rows back: every card in view is built anew. Where the table was scrolled to, while it was parked.
    pub(super) fn unpark(&self) -> Option<f64> {
        let at = self.parked_at.take()?;
        self.waiting.set(true);
        self.lose_rows();
        Some(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_fall_behind_decides_whether_to_follow_and_appends_keep_their_rows() {
        let backlog = Backlog::default();
        backlog.hold(true);
        backlog.hold(false);
        backlog.note(3);
        assert!(backlog.is_waiting() && backlog.follows());
        assert_eq!(backlog.take(), Some(BTreeSet::from([3])));
        assert!(!backlog.is_waiting());
        backlog.hold(false);
        backlog.lose_rows();
        backlog.note(4);
        assert_eq!(backlog.take(), None, "every card in view is built anew");
    }

    #[test]
    fn a_parked_table_comes_back_where_it_was_with_every_card_anew() {
        let backlog = Backlog::default();
        assert_eq!(backlog.unpark(), None);
        backlog.hold(false);
        backlog.park(120.0);
        assert!(backlog.is_parked());
        assert_eq!(backlog.unpark(), Some(120.0));
        assert!(!backlog.is_parked() && backlog.is_waiting());
        assert_eq!(backlog.take(), None);
    }
}
