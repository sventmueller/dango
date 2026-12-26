//! What the self-test reads from and does with the parts of `console.rs`, kept out of its production code.

use super::*;

impl ConsoleTab {
    pub(crate) fn shown_text(&self) -> String {
        self.text.string().to_string()
    }

    pub(crate) fn input_field(&self) -> Retained<NSTextField> {
        self.input.clone()
    }

    /// Whether the field for expressions shows, for the self-test.
    pub(crate) fn takes_input(&self) -> bool {
        !self.input.isHiddenOrHasHiddenAncestor()
    }
}
