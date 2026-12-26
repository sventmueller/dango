//! The self-test's hooks of `pointer.rs`.

use super::*;

pub(crate) fn hand(view: &TerminalView) -> bool {
    view.ivars().mouse.pointer.hand.get()
}
