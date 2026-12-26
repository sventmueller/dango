//! Where the next document of a window goes and what its new window tab does: whoever opens one says so around the
//! call that opens it, and what was said before counts again once that call returns.

use std::cell::{Cell, RefCell};

use crate::flag::Raised;
use crate::order::Order;

/// What a new window tab joins in the tab bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Joins {
    /// The tab of the document `open_beside` named.
    Beside(Order),
    /// The last tab of the bar.
    Last,
    /// The tab in front.
    Front,
}

/// What was said of the document about to open: the target `T` it goes to, and the document `I` its tab goes beside.
pub struct Placing<T, I> {
    target: RefCell<Option<T>>,
    /// Whether a new window tab goes to the end of the tab bar instead of after the one in front.
    at_end: Cell<bool>,
    /// The document a new window tab goes beside instead of the tab in front.
    beside: Cell<Option<(I, Order)>>,
    /// Whether a tab that is selected leaves the window where it is among the others, without the focus.
    stays_behind: Cell<bool>,
    /// Whether a document opens in a window tab of its own without coming to the front.
    quiet: Cell<bool>,
}

impl<T, I> Default for Placing<T, I> {
    fn default() -> Placing<T, I> {
        Placing {
            target: RefCell::default(),
            at_end: Cell::default(),
            beside: Cell::default(),
            stays_behind: Cell::default(),
            quiet: Cell::default(),
        }
    }
}

impl<T: Clone, I: Copy> Placing<T, I> {
    pub fn target(&self) -> Option<T> {
        self.target.borrow().clone()
    }

    pub fn at(&self, target: T, open: impl FnOnce()) {
        let before = self.target.replace(Some(target));
        open();
        *self.target.borrow_mut() = before;
    }

    pub fn at_end<R>(&self, open: impl FnOnce() -> R) -> R {
        let before = self.at_end.replace(true);
        let opened = open();
        self.at_end.set(before);
        opened
    }

    pub fn beside(&self, id: I, order: Order, open: impl FnOnce()) {
        let before = self.beside.replace(Some((id, order)));
        open();
        self.beside.set(before);
    }

    /// The document a new window tab goes beside, if one was named.
    pub fn named(&self) -> Option<I> {
        self.beside.get().map(|(id, _)| id)
    }

    /// What a new window tab joins; `named_is_open` says whether the document `named` answers still has a tab.
    pub fn joins(&self, named_is_open: bool) -> Joins {
        match self.beside.get() {
            Some((_, order)) if named_is_open => Joins::Beside(order),
            _ if self.at_end.get() => Joins::Last,
            _ => Joins::Front,
        }
    }

    pub fn behind(&self, open: impl FnOnce()) {
        let _behind = Raised::raise(&self.stays_behind);
        open();
    }

    pub fn stays_behind(&self) -> bool {
        self.stays_behind.get()
    }

    pub fn quietly<R>(&self, open: impl FnOnce() -> R) -> R {
        let _quiet = Raised::raise(&self.quiet);
        open()
    }

    pub fn is_quiet(&self) -> bool {
        self.quiet.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_counts_while_its_document_opens_and_the_outer_one_again_afterwards() {
        let placing = Placing::<u8, u64>::default();
        placing.at(1, || {
            placing.at(2, || assert_eq!(placing.target(), Some(2)));
            assert_eq!(placing.target(), Some(1));
        });
        assert!(placing.target().is_none());
    }

    #[test]
    fn a_new_tab_joins_the_front_unless_told_otherwise() {
        let placing = Placing::<u8, u64>::default();
        assert_eq!(placing.joins(false), Joins::Front);
        placing.at_end(|| assert_eq!(placing.joins(false), Joins::Last));
        assert_eq!(placing.joins(false), Joins::Front);
    }

    #[test]
    fn a_named_document_goes_before_the_end_of_the_bar_while_it_is_open() {
        let placing = Placing::<u8, u64>::default();
        placing.at_end(|| {
            placing.beside(4, Order::Before, || {
                assert_eq!(placing.named(), Some(4));
                assert_eq!(placing.joins(true), Joins::Beside(Order::Before));
                assert_eq!(placing.joins(false), Joins::Last);
            });
        });
        assert_eq!(placing.named(), None);
    }

    #[test]
    fn a_window_stays_behind_only_while_its_documents_open() {
        let placing = Placing::<u8, u64>::default();
        placing.behind(|| assert!(placing.stays_behind()));
        assert!(!placing.stays_behind());
    }

    #[test]
    fn documents_open_quietly_only_while_asked() {
        let placing = Placing::<u8, u64>::default();
        assert!(placing.quietly(|| placing.is_quiet()));
        assert!(!placing.is_quiet());
    }
}
