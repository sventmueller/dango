//! The popover about the text under the mouse.

use objc2::rc::Retained;
use objc2_app_kit::NSPopover;
use objc2_foundation::{NSPoint, NSRect};

#[derive(Default)]
pub(crate) struct State {
    /// Where the mouse rests, in the view's coordinates.
    pub(crate) rest: Option<NSPoint>,
    /// Counts questions, so that an answer to an older one is dropped.
    pub(crate) asked: u64,
    pub(crate) popover: Option<Retained<NSPopover>>,
    /// The area the shown popover is about, in the view's coordinates; leaving it closes the popover.
    pub(crate) about: Option<NSRect>,
    /// The text shown, for the self-test.
    pub(crate) shown: String,
}

impl State {
    /// The number of a new question, whose answer shows only while `asked` is still that number.
    pub(crate) fn ask(&mut self) -> u64 {
        self.asked += 1;
        self.asked
    }

    /// Forgets the popover, for the caller to close, and drops the answer still on its way.
    pub(crate) fn dismiss(&mut self) -> Option<Retained<NSPopover>> {
        self.asked += 1;
        self.about = None;
        self.popover.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_that_comes_after_the_text_changed_is_an_old_one() {
        let mut hover = State::default();
        let asked = hover.ask();
        assert_eq!(hover.asked, asked, "nothing happened since");
        assert!(hover.dismiss().is_none());
        assert_ne!(hover.asked, asked);
    }
}
