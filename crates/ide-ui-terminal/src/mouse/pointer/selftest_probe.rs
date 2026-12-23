//! The self-test's hooks of `pointer.rs`.

use super::*;

/// Whether the pointing hand shows over `view`.
pub(crate) fn hand(view: &TerminalView) -> bool {
    view.ivars().mouse.pointer.hand.get()
}
