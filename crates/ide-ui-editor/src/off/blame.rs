//! The editor without blame.

use objc2::rc::Retained;
use objc2_app_kit::{NSEvent, NSMenuItem};

use crate::view::EditorTextView;

pub(crate) fn cursor_moved(_view: &EditorTextView) {}

pub(crate) fn marks_changed(_view: &EditorTextView) {}

pub(crate) fn mouse_moved(_view: &EditorTextView, _event: &NSEvent) {}

pub(crate) fn forget() {}

pub(crate) fn validate(_view: &EditorTextView, _item: &NSMenuItem) -> Option<bool> {
    None
}

pub(crate) fn context_items(_view: &EditorTextView) -> Vec<Retained<NSMenuItem>> {
    Vec::new()
}
