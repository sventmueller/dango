//! What the self-test reads from and does with the parts of `dialogs.rs`, kept out of its production code.

use std::cell::RefCell;

use super::*;

/// A panel with its text fields.
type Asking = (Retained<objc2_app_kit::NSAlert>, Vec<Retained<NSTextField>>);

/// The panel with text fields that shows, for the self-test to fill in.
#[derive(Default)]
pub(crate) struct Dialogs {
    asking: RefCell<Option<Asking>>,
}

impl Dialogs {
    pub(super) fn asks(&self, alert: &Alert, fields: &[Retained<NSTextField>]) {
        *self.asking.borrow_mut() = Some((objc2::Message::retain(alert.ns()), fields.to_vec()));
    }

    pub(super) fn answered(&self) {
        self.asking.borrow_mut().take();
    }

    /// Fills the fields of the panel that asks with `texts` and closes it with its first button, as the self-test's
    /// user; whether a panel was asking.
    pub(crate) fn answer(&self, texts: &[&str]) -> bool {
        let Some((alert, fields)) = self.asking.borrow().clone() else {
            return false;
        };
        for (field, text) in fields.iter().zip(texts) {
            field.setStringValue(&ns(text));
        }
        let Some(first) = alert.buttons().firstObject() else {
            return false;
        };
        // SAFETY: Clicking the alert's own button ends its sheet as a person would; a nil sender is allowed.
        unsafe { first.performClick(None) };
        true
    }
}
