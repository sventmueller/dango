//! The editor without diagnostics at the end of their lines.

use objc2_app_kit::NSMenuItem;

use crate::view::{EditorTextView, State};

pub(crate) fn refresh(_view: &EditorTextView) {}

pub(crate) fn forget(_cx: &State) {}

pub(crate) fn validate(_cx: &State, _item: &NSMenuItem) -> Option<bool> {
    None
}
