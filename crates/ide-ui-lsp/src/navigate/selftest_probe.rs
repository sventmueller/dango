//! What the self-test reads from and does with the parts of `navigate.rs`, kept out of its production code.

use super::*;

fn open_sheet(state: &LspState) -> Option<Retained<LocationSheet>> {
    let sheet = state.location_sheet.sheet.borrow().clone()?;
    sheet.downcast().ok()
}

/// The titles the open location sheet lists, for the self-test.
pub fn listed(state: &LspState) -> Vec<String> {
    open_sheet(state)
        .as_ref()
        .map(|s| s.ivars().entries.borrow().iter().map(|e| e.title.clone()).collect())
        .unwrap_or_default()
}

/// Whether a navigation request waits for the server's answer, for the self-test.
pub fn searching(state: &LspState) -> bool {
    state.location_sheet.searches.borrow().running()
}

/// Closes the open location sheet, for the self-test.
pub fn close_list(state: &LspState) {
    if let Some(sheet) = open_sheet(state) {
        sheet.close();
    }
}

/// The titles of the menu of symbols the last "Symbole" command built, for the self-test.
pub fn symbol_titles(state: &LspState) -> Option<Vec<String>> {
    let menu = state.location_sheet.symbols.borrow().clone()?;
    Some(menu.itemArray().iter().map(|item| item.title().to_string()).collect())
}

/// Chooses the entry titled `title` of the menu of symbols for `view` as the menu sends it; whether there was one.
pub fn choose_symbol(view: &dyn Editor, title: &str) -> bool {
    let menu = state_of(view).location_sheet.symbols.borrow().clone();
    let Some(item) = menu.and_then(|menu| menu.itemArray().iter().find(|item| item.title().to_string() == title))
    else {
        return false;
    };
    let app = objc2_app_kit::NSApplication::sharedApplication(view.mtm());
    let target: &objc2_app_kit::NSTextView = view;
    // SAFETY: The entry's own action, sent to the editor with the entry as the sender, as the menu sends it.
    unsafe { app.sendAction_to_from(sel!(ideJumpToOffset:), Some(target), Some(&item)) };
    true
}
