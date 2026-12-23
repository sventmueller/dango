//! The editor without Sticky Scroll.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSMenuItem, NSScrollView, NSView};
use objc2_foundation::NSRange;

use crate::view::{EditorTextView, State};

pub(crate) fn attach(
    _mtm: MainThreadMarker,
    _scroll: &NSScrollView,
    _editor: &EditorTextView,
) -> Option<Retained<NSView>> {
    None
}

pub(crate) fn refresh(_view: &EditorTextView) {}

#[cfg(feature = "syntax")]
pub(crate) fn schedule(_view: &EditorTextView, _lines: bool) {}

pub(crate) fn scrolled(_view: &EditorTextView) {}

pub(crate) fn keep_clear(_view: &EditorTextView, _range: NSRange) {}

pub(crate) fn forget(_cx: &State) {}

pub(crate) fn validate(_cx: &State, _item: &NSMenuItem) -> Option<bool> {
    None
}
