//! What the self-test reads from and does with the parts of `navigate.rs`, kept out of its production code.

use super::*;

/// The titles the open location sheet lists, for the self-test.
pub fn listed() -> Vec<String> {
    crate::host::state()
        .location_sheet
        .sheet
        .borrow()
        .as_ref()
        .map(|s| s.ivars().entries.borrow().iter().map(|e| e.title.clone()).collect())
        .unwrap_or_default()
}

/// Whether a navigation request waits for the server's answer, for the self-test.
pub fn searching() -> bool {
    crate::host::state().location_sheet.searches.borrow().running()
}

/// Closes the open location sheet, for the self-test.
pub fn close_list() {
    let sheet = crate::host::state().location_sheet.sheet.borrow().clone();
    if let Some(sheet) = sheet {
        sheet.close();
    }
}

/// The menu of symbols the last "Symbole" command built, for the self-test.
pub fn shown_symbols() -> Option<Retained<NSMenu>> {
    crate::host::state().location_sheet.symbols.borrow().clone()
}
