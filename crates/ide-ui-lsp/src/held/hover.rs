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
