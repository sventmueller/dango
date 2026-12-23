//! The keyboard focus of a terminal view, which it has only as the first responder of the key window.

use std::cell::Cell;

#[derive(Default)]
pub(crate) struct Focus {
    first_responder: Cell<bool>,
    focused: Cell<bool>,
}

impl Focus {
    pub(crate) fn focused(&self) -> bool {
        self.focused.get()
    }

    /// The view became its window's first responder or gave that up; `settle` says what follows.
    pub(crate) fn responds(&self, first_responder: bool) {
        self.first_responder.set(first_responder);
    }

    /// The focus as it is now that the view's window is `key` or not, if that changed it.
    pub(crate) fn settle(&self, key: bool) -> Option<bool> {
        let focused = self.first_responder.get() && key;
        (self.focused.replace(focused) != focused).then_some(focused)
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(super) use selftest_probe::pin;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_focus_needs_the_first_responder_and_the_key_window_and_changes_are_told_once() {
        let focus = Focus::default();
        assert_eq!(focus.settle(true), None, "another view has the keys");
        focus.responds(true);
        assert_eq!(focus.settle(false), None, "the window is behind another");
        assert_eq!(focus.settle(true), Some(true));
        assert!(focus.focused());
        assert_eq!(focus.settle(true), None);
        assert_eq!(focus.settle(false), Some(false));
        assert_eq!(focus.settle(true), Some(true), "still the first responder");
        focus.responds(false);
        assert_eq!(focus.settle(true), Some(false));
    }
}
