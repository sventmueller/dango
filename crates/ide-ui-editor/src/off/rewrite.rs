//! The editor without rewriting by a model.

use objc2::runtime::Sel;
use objc2_app_kit::{NSMenuItem, NSView};

use crate::view::EditorTextView;

pub(crate) fn command(_view: &EditorTextView, _command: Sel) -> bool {
    false
}

pub(crate) fn validate(_view: &EditorTextView, _item: &NSMenuItem) -> Option<bool> {
    None
}

pub(crate) fn follow_soon(_view: &EditorTextView) {}

pub(crate) fn scrolled(_view: &EditorTextView) {}

pub(crate) fn font_changed(_view: &EditorTextView) {}

pub(crate) fn holds(_view: &EditorTextView, _responder: &NSView) -> bool {
    false
}
