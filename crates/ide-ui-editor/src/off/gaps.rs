//! The text system of an editor whose lines have no gaps: AppKit's own layout manager, and the line fragments of a
//! layout fragment, which the line numbers, whitespace marks and jumps read.

use objc2::rc::Retained;
use objc2_app_kit::{NSTextLayoutFragment, NSTextLayoutManager, NSTextLineFragment};
use objc2_foundation::NSArray;

/// AppKit's own layout manager, since no line has a gap.
pub(crate) struct GapLayoutManager;

impl GapLayoutManager {
    #[expect(clippy::new_ret_no_self, reason = "it stands in for the layout manager with gaps")]
    pub(crate) fn new() -> Retained<NSTextLayoutManager> {
        NSTextLayoutManager::new()
    }
}

/// The line fragments of `fragment`; none before TextKit laid it out, when it answers nil although its header says it
/// never does.
pub(crate) fn line_fragments(fragment: &NSTextLayoutFragment) -> Option<Retained<NSArray<NSTextLineFragment>>> {
    // SAFETY: `textLineFragments` takes no arguments and returns an array of line fragments, or nil before layout.
    unsafe { objc2::msg_send![fragment, textLineFragments] }
}
