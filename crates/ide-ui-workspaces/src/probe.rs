//! What the self-test reads from and does with the workspaces panel and the folder sheet of a server. The app holds
//! both, so each function takes the one it is about.

use crate::browse::{FolderBrowser, Folders};
use crate::model::PinnedRow;
use crate::panel::{Status, WorkspacesPanel};

/// The rows' titles and second lines as their cells show them, the one that shows marked with "*", a server's heading
/// with "#".
pub fn row_texts(panel: &WorkspacesPanel) -> Vec<String> {
    panel.row_texts()
}

/// The row above all others, none where the panel shows none.
pub fn pinned_row(panel: &WorkspacesPanel) -> Option<PinnedRow> {
    panel.pinned_row()
}

/// Clicks that row, as the user does.
pub fn click_pinned(panel: &WorkspacesPanel) {
    panel.click_pinned();
}

/// What each row's dot shows; a heading shows none.
pub fn row_statuses(panel: &WorkspacesPanel) -> Vec<Status> {
    panel.row_statuses()
}

/// Clicks row `row`, as the user does.
pub fn click_row(panel: &WorkspacesPanel, row: usize) {
    panel.click_row(row);
}

/// Drops row `from` before row `to`, as dragging does; whether the order changed.
pub fn drop_row(panel: &WorkspacesPanel, from: usize, to: usize) -> bool {
    panel.drop_row(from, to)
}

/// Whether the title row has "+".
pub fn has_plus(panel: &WorkspacesPanel) -> bool {
    panel.has_plus()
}

/// The titles of the menu of "+" and whether each is enabled.
pub fn plus_menu(panel: &WorkspacesPanel) -> Vec<(String, bool)> {
    panel.plus_menu()
}

pub fn context_items(panel: &WorkspacesPanel, row: usize) -> Vec<String> {
    panel.context_items(row)
}

/// Chooses `title` in the context menu of row `row`, as the user does; whether it has that item.
pub fn press_context_item(panel: &WorkspacesPanel, row: usize, title: &str) -> bool {
    panel.press_context_item(row, title)
}

pub fn browser_folders(browser: &FolderBrowser) -> Folders {
    browser.folders()
}

/// Chooses the selected folder, else the one shown, as the sheet's "Anlegen" does.
pub fn press_browser_choose(browser: &FolderBrowser) {
    browser.choose();
}
