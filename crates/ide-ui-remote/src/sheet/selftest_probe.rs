//! Filling the sheet as the user would, for the self-test.

use ide_ui_common::util::ns;

use crate::workspace::Shared;

/// Fills the sheet that asks now with `values` for host, port, user, password and folder and presses its first
/// button, or with `None` its second; whether one asked.
pub(crate) fn fill_shown(shared: &Shared, values: Option<&[&str]>) -> bool {
    let Some((alert, fields)) = shared.sheet.borrow().clone() else {
        return false;
    };
    if let Some(values) = values {
        for (field, value) in fields.iter().zip(values) {
            field.setStringValue(&ns(value));
        }
    }
    let buttons = alert.buttons();
    let index = if values.is_some() { 0 } else { 1 };
    if index < buttons.count() {
        // SAFETY: A click without a sender, which ends the sheet as the mouse would.
        unsafe { buttons.objectAtIndex(index).performClick(None) };
    }
    true
}
