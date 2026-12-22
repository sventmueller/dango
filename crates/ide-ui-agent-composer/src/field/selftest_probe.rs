//! The self-test's hooks of `field.rs`.

use super::ComposeField;

/// How many pastes and drops still wait for their attachments in `field`.
pub fn arrivals(field: &ComposeField) -> usize {
    field.attached.borrow().arrivals()
}
