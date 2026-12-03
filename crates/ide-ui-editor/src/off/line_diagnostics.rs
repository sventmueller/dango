//! The editor without diagnostics at the end of their lines.

use ide_document::Change;
use objc2_app_kit::NSMenuItem;

use crate::{EditorTextView, State};

pub(crate) fn edited(_view: &EditorTextView, _changes: &[Change]) {}

pub(crate) fn refresh(_view: &EditorTextView) {}

pub(crate) fn forget(_cx: &State) {}

pub(crate) fn validate(_cx: &State, _item: &NSMenuItem) -> Option<bool> {
    None
}
