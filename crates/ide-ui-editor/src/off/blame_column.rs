//! The editor without a blame column.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSScrollView, NSView};

use crate::view::EditorTextView;

pub(crate) fn column(
    _mtm: MainThreadMarker,
    _scroll: &NSScrollView,
    _editor: &EditorTextView,
) -> Option<Retained<NSView>> {
    None
}

pub(crate) fn fit(_view: &EditorTextView) {}

pub(crate) fn redraw(_view: &EditorTextView) {}
