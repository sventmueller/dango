//! The self-test's hooks of `sheet.rs`.

use super::*;

impl Sheet {
    pub(crate) fn text(&self) -> String {
        self.label.stringValue().to_string()
    }
}
