//! The self-test's hooks of `gone.rs`.

use super::*;

/// Whether `page` says that its folder is gone.
pub(crate) fn shown(page: &NSView) -> bool {
    note_on(page).is_some()
}
