//! The editor without text that is not in the file: the line fragments of a layout fragment, which the line numbers,
//! whitespace marks and jumps read, and no insets.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSEvent;
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSString};

use crate::view::EditorTextView;

pub(crate) fn attach(_view: &EditorTextView) {}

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
