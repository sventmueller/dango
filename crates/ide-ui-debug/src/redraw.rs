//! When the lists show the model again: at once after what the user did, and once for the many answers an adapter
//! gives in a burst.

use std::cell::Cell;

/// What the lists show that changed in the model since they were last shown again.
#[derive(Default)]
pub(crate) struct Redraw(Cell<Due>);

#[derive(Debug, Clone, Copy, Default)]
struct Due {
    panel: bool,
    inspector: bool,
    /// A turn of the main loop is asked to show them.
    queued: bool,
}

impl Redraw {
    /// The inspector is out of date, and with `panel` the panel's list too; whether a turn has to be asked for.
    pub(crate) fn later(&self, panel: bool) -> bool {
        let due = self.0.get();
        self.0.set(Due {
            panel: due.panel || panel,
            inspector: true,
            queued: true,
        });
        !due.queued
    }

    /// The turn that was asked for has come.
    pub(crate) fn turn_came(&self) {
        self.0.set(Due {
            queued: false,
            ..self.0.get()
        });
    }

    /// Whether anything is out of date: `Some(true)` when the panel's list is too.
    pub(crate) fn due(&self) -> Option<bool> {
        let due = self.0.get();
        (due.panel || due.inspector).then_some(due.panel)
    }

    /// The lists are shown again now.
    pub(crate) fn shown(&self) {
        self.0.set(Due {
            queued: self.0.get().queued,
            ..Due::default()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_of_answers_asks_for_one_turn_and_shows_all_they_touched() {
        let redraw = Redraw::default();
        assert_eq!(redraw.due(), None);
        assert!(redraw.later(false));
        assert_eq!(redraw.due(), Some(false));
        assert!(!redraw.later(true) && !redraw.later(false));
        redraw.turn_came();
        assert_eq!(redraw.due(), Some(true));
        redraw.shown();
        assert_eq!(redraw.due(), None);
        assert!(redraw.later(false), "the next burst asks again");
    }

    #[test]
    fn lists_shown_before_the_turn_came_leave_it_nothing_to_do() {
        let redraw = Redraw::default();
        redraw.later(true);
        redraw.shown();
        assert!(!redraw.later(false), "the turn is still on its way");
        redraw.shown();
        redraw.turn_came();
        assert_eq!(redraw.due(), None);
    }
}
