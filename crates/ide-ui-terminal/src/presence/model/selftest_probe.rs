//! The self-test's hooks of `model.rs`.

use super::*;

/// Gives the view the focus until it settles anew, whatever its window says.
pub(in crate::presence) fn pin(focus: &Focus) {
    focus.focused.set(true);
}
