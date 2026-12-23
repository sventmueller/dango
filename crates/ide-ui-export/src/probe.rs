//! What the self-test reads of a running or failed export and does with its sheet.

use crate::run::{find, sheet_button, state};
use crate::sheet::Sheet;

/// Whether the export `number` still runs.
pub fn running(number: u64) -> bool {
    find(&state(), number).is_some()
}

/// What the sheet of the export `number` says, while it runs or after it failed.
pub fn sheet_text(number: u64) -> Option<String> {
    let state = state();
    if let Some(text) = find(&state, number).and_then(|run| run.sheet.borrow().as_ref().map(Sheet::text)) {
        return Some(text);
    }
    state
        .failed
        .borrow()
        .iter()
        .find(|(n, _)| *n == number)
        .map(|(_, sheet)| sheet.text())
}

/// Presses the button of the sheet of the export `number`, as the user does.
pub fn press_sheet_button(number: u64) {
    let failed = state().failed.borrow().iter().any(|(n, _)| *n == number);
    sheet_button(number, failed);
}
