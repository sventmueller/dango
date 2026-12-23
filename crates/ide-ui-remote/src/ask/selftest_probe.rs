//! Answering ssh's question as the user would, for the self-test.

use ide_ui_common::util::ns;

use crate::workspace::Shared;

/// Answers the question a sheet asks now with `text`, as typing it and the first button would, or cancels with
/// `None`; its heading, if one asked.
pub(crate) fn answer_shown(shared: &Shared, text: Option<&str>) -> Option<String> {
    let (alert, field) = shared.asking.borrow().clone()?;
    let heading = alert.messageText().to_string();
    if let (Some(field), Some(text)) = (&field, text) {
        field.setStringValue(&ns(text));
    }
    let buttons = alert.buttons();
    let index = if text.is_some() { 0 } else { 1 };
    if index < buttons.count() {
        // SAFETY: A click without a sender, which ends the sheet as the mouse would.
        unsafe { buttons.objectAtIndex(index).performClick(None) };
    }
    Some(heading)
}
