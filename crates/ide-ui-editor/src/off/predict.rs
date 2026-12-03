//! The editor without edit prediction.

use objc2::MainThreadMarker;
use objc2::runtime::Sel;
use objc2_app_kit::{NSMenuItem, NSStackView};

use crate::EditorTextView;

pub(crate) fn changed(_cx: &crate::State, _view: &EditorTextView) {}

pub(crate) fn before_edit(_view: &EditorTextView) {}

pub(crate) fn before_command(_view: &EditorTextView, _command: Sel) {}

pub(crate) fn moved(_view: &EditorTextView) {}

pub(crate) fn forget(_view: &EditorTextView) {}

pub(crate) fn command(_view: &EditorTextView, _command: Sel) -> bool {
    false
}

pub(crate) fn validate(_cx: &crate::State, _view: &EditorTextView, _item: &NSMenuItem) -> Option<bool> {
    None
}

pub(crate) fn status_items(_mtm: MainThreadMarker, _view: &EditorTextView, _stack: &NSStackView) {}
