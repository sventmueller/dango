//! Where the start of each terminal view stands that runs in a server.

use std::cell::RefCell;
use std::collections::HashMap;

/// Where the start of a terminal view stands; a view none is kept of has nothing on the way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    /// The open or start of its tab is on the way.
    Starting,
    /// The server lost its terminal, as it does when it restarts with the Mac: it starts once the server's list, which
    /// may keep its tab, was followed.
    AwaitsList,
    /// It waits for its folder to be trusted (E441).
    Locked,
    /// Its open got no answer; it starts again under the same key as the lists are read (F4).
    Unanswered,
    /// It joins this terminal of the server as its shell starts.
    Prepared(u64),
}

/// The starts of the terminal views, by view.
#[derive(Default)]
pub(crate) struct TerminalStarts(RefCell<HashMap<u64, Standing>>);

impl TerminalStarts {
    pub(crate) fn set(&self, view: u64, standing: Standing) {
        self.0.borrow_mut().insert(view, standing);
    }

    /// Nothing is on the way for `view` any more.
    pub(crate) fn settled(&self, view: u64) {
        self.0.borrow_mut().remove(&view);
    }

    /// Whether what `view` waits for comes by itself, so nothing is to start now.
    pub(crate) fn waits(&self, view: u64) -> bool {
        matches!(
            self.0.borrow().get(&view),
            Some(Standing::Starting | Standing::AwaitsList)
        )
    }

    /// The views that wait for their folder to be trusted.
    pub(crate) fn locked(&self) -> Vec<u64> {
        self.all(Standing::Locked)
    }

    /// The views whose open got no answer, taken once.
    pub(crate) fn take_unanswered(&self) -> Vec<u64> {
        let views = self.all(Standing::Unanswered);
        self.0
            .borrow_mut()
            .retain(|_, standing| *standing != Standing::Unanswered);
        views
    }

    /// Whether `view` waited for the server's list, which was followed now.
    pub(crate) fn take_awaiting(&self, view: u64) -> bool {
        let mut starts = self.0.borrow_mut();
        let awaits = starts.get(&view) == Some(&Standing::AwaitsList);
        if awaits {
            starts.remove(&view);
        }
        awaits
    }

    /// The server's terminal `view` joins, taken once.
    pub(crate) fn take_prepared(&self, view: u64) -> Option<u64> {
        let mut starts = self.0.borrow_mut();
        let Some(Standing::Prepared(terminal)) = starts.get(&view).copied() else {
            return None;
        };
        starts.remove(&view);
        Some(terminal)
    }

    fn all(&self, wanted: Standing) -> Vec<u64> {
        let starts = self.0.borrow();
        (starts.iter())
            .filter(|(_, standing)| **standing == wanted)
            .map(|(view, _)| *view)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_stands_at_one_place_of_its_start() {
        let starts = TerminalStarts::default();
        starts.set(1, Standing::Locked);
        assert_eq!(starts.locked(), [1]);
        starts.set(1, Standing::Starting);
        assert!(starts.locked().is_empty() && starts.waits(1));
        starts.settled(1);
        assert!(!starts.waits(1));
    }

    #[test]
    fn what_a_view_waits_for_is_taken_once() {
        let starts = TerminalStarts::default();
        starts.set(1, Standing::Prepared(7));
        starts.set(2, Standing::Unanswered);
        starts.set(3, Standing::AwaitsList);
        assert!(!starts.take_awaiting(1) && starts.take_prepared(3).is_none());
        assert_eq!((starts.take_prepared(1), starts.take_prepared(1)), (Some(7), None));
        assert_eq!(starts.take_unanswered(), [2]);
        assert!(starts.take_unanswered().is_empty());
        assert!(starts.waits(3) && starts.take_awaiting(3) && !starts.waits(3));
    }
}
