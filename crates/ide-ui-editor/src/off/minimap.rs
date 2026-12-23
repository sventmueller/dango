//! The editor without a minimap.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSMenuItem, NSScrollView, NSView};

use crate::view::{EditorTextView, State};

pub(crate) fn column(
    _mtm: MainThreadMarker,
    _scroll: &NSScrollView,
    _editor: &EditorTextView,
) -> Option<Retained<NSView>> {
    None
}

pub(crate) fn redraw(_view: &EditorTextView) {}

pub(crate) fn follow_setting(_cx: &State, _view: &EditorTextView) {}

pub(crate) fn forget(_cx: &State) {}

pub(crate) fn held_lines(_view: &EditorTextView) -> usize {
    0
}

pub(crate) fn release_lines(_view: &EditorTextView) {}

pub(crate) fn validate(_cx: &State, _item: &NSMenuItem) -> Option<bool> {
    None
}
