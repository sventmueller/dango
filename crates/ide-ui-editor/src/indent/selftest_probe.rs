//! The self-test's hooks of `indent.rs`.

use super::*;

/// The status bar's indentation title and charset warning of `view`, for the self-test.
pub fn shown(view: &EditorTextView) -> (String, Option<String>) {
    let state = view.ivars().spacing.borrow();
    let title = state.button.as_ref().map(|b| b.title().to_string()).unwrap_or_default();
    let warning = state
        .warning
        .as_ref()
        .filter(|w| !w.isHidden())
        .map(|w| w.stringValue().to_string());
    (title, warning)
}

/// The titles of the entries the indentation menu of `view` ticks.
pub fn ticked_in_menu(view: &EditorTextView) -> Vec<String> {
    menu(view)
        .itemArray()
        .iter()
        .filter(|item| item.state() == NSControlStateValueOn)
        .map(|item| item.title().to_string())
        .collect()
}

/// Chooses the entry titled `title` of the indentation menu of `view` as the menu sends it; whether there was one.
pub fn choose_in_menu(view: &EditorTextView, title: &str) -> bool {
    let menu = menu(view);
    let Some(item) = menu.itemArray().iter().find(|item| item.title().to_string() == title) else {
        return false;
    };
    let app = objc2_app_kit::NSApplication::sharedApplication(view.mtm());
    // SAFETY: The entry's own action, sent to the editor with the entry as the sender, as the menu sends it.
    unsafe { app.sendAction_to_from(sel!(ideSetIndent:), Some(view), Some(&item)) };
    true
}
