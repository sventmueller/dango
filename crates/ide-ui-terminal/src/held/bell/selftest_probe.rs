//! The self-test's hooks of `bell.rs`.

use super::*;

impl Bell {
    /// Whether a bell rang since the view opened.
    pub(crate) fn has_rung(&self) -> bool {
        self.last.get().is_some()
    }
}
