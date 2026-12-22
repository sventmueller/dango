//! The editor without text that is not in the file: the line fragments of a layout fragment, which the line numbers,
//! whitespace marks and jumps read, and no insets.

use ide_document::Change;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSEvent, NSTextLayoutFragment, NSTextLayoutManager, NSTextLineFragment};
use objc2_foundation::{NSArray, NSDictionary, NSPoint, NSRect, NSString};

use crate::EditorTextView;

/// The part of the app an inset belongs to.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Layer {
    Inlay,
    Diagnostics,
    Blame,
}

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

pub(crate) fn attach(_view: &EditorTextView) {}

pub(crate) fn clear(_view: &EditorTextView, _layer: Layer) {}

pub(crate) fn reset(_view: &EditorTextView) {}

pub(crate) fn shift(_view: &EditorTextView, _change: &Change) {}

pub(crate) fn strip_typing(_view: &EditorTextView) {}

pub(crate) fn draw(_view: &EditorTextView, _dirty: NSRect) {}

pub(crate) fn hits(_view: &EditorTextView, _point: NSPoint) -> bool {
    false
}

pub(crate) fn click(_view: &EditorTextView, _point: NSPoint) -> bool {
    false
}

pub(crate) fn click_gap(_view: &EditorTextView, _event: &NSEvent) -> bool {
    false
}

pub(crate) fn tooltip(_view: &EditorTextView, _point: NSPoint) -> Option<String> {
    None
}

pub(crate) fn offers(_view: &EditorTextView) -> Vec<(NSRect, bool, bool)> {
    Vec::new()
}

pub(crate) fn retarget(_view: &EditorTextView, _event: &NSEvent) -> Option<Retained<NSEvent>> {
    None
}

pub(crate) fn without_kern(
    _attributes: &NSDictionary<NSString, AnyObject>,
) -> Option<Retained<NSDictionary<NSString, AnyObject>>> {
    None
}

pub(crate) fn beside_gaps(
    _view: &EditorTextView,
    _range: objc2_foundation::NSRange,
    rects: Retained<objc2_foundation::NSArray<objc2_foundation::NSValue>>,
) -> Option<Retained<objc2_foundation::NSArray<objc2_foundation::NSValue>>> {
    Some(rects)
}
