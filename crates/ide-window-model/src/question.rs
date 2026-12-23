//! When the window asks whether the user trusts its folder: at once, or once the window can show the question.

use std::cell::Cell;

/// The question whether the user trusts the folder, while it waits.
#[derive(Default)]
pub struct Question {
    waits: Cell<bool>,
    /// Whether it waits for the user to come to the window, which opened behind the others; its sheet would bring the
    /// window forward.
    for_key: Cell<bool>,
}

impl Question {
    pub fn wait(&self) {
        self.waits.set(true);
    }

    pub fn wait_for_key(&self) {
        self.for_key.set(true);
    }

    /// Whether the question is to be asked now, which ends its wait. `on_screen` and `is_key` say whether the window
    /// shows and has the focus.
    pub fn is_due(&self, on_screen: impl FnOnce() -> bool, is_key: impl FnOnce() -> bool) -> bool {
        if !self.waits.get() || !on_screen() || (self.for_key.get() && !is_key()) {
            return false;
        }
        self.for_key.set(false);
        self.waits.set(false);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_waits_for_the_window_and_is_asked_once() {
        let question = Question::default();
        assert!(!question.is_due(|| true, || true));
        question.wait();
        assert!(!question.is_due(|| false, || true));
        assert!(question.is_due(|| true, || false));
        assert!(!question.is_due(|| true, || true));
    }

    #[test]
    fn behind_the_others_it_waits_for_the_focus_too() {
        let question = Question::default();
        question.wait_for_key();
        question.wait();
        assert!(!question.is_due(|| true, || false));
        assert!(question.is_due(|| true, || true));
        question.wait();
        assert!(question.is_due(|| true, || false));
    }
}
