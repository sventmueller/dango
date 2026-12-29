//! What the self-test reads from and does with the workspaces panel, kept out of its production code.

use super::*;
use objc2_app_kit::NSAccessibility;

impl WorkspacesPanel {
    pub(crate) fn pinned_row(&self) -> Option<crate::model::PinnedRow> {
        self.ui().pinned.row()
    }

    /// Clicks the row above all others, as the user does.
    pub(crate) fn click_pinned(&self) {
        self.ui().pinned.press();
    }

    /// The rows' titles and second lines as their cells show them, the one that shows marked with "*", a server's
    /// heading with "#".
    pub(crate) fn row_texts(&self) -> Vec<String> {
        self.ivars()
            .items
            .borrow()
            .iter()
            .map(|item| match item {
                rows::Item::Row(row) => {
                    let cell = rows::cell(self.mtm(), row);
                    let label = cell.accessibilityLabel().map(|l| l.to_string()).unwrap_or_default();
                    if row.shown { format!("*{label}") } else { label }
                }
                rows::Item::Heading { title, .. } => format!("#{title}"),
            })
            .collect()
    }

    /// What each row's dot shows, as the panel holds it now; a heading shows none.
    pub(crate) fn row_statuses(&self) -> Vec<Status> {
        (self.ivars().items.borrow().iter())
            .map(|item| match item {
                rows::Item::Row(row) => row.status,
                rows::Item::Heading { .. } => Status::Quiet,
            })
            .collect()
    }

    /// Clicks row `row`, as the user does.
    pub(crate) fn click_row(&self, row: usize) {
        if let Some(target) = self.member_at(isize::try_from(row).unwrap_or(-1)) {
            self.workspaces_host().show(target.id);
        }
    }

    /// Drops row `from` before row `to`, as dragging does.
    pub(crate) fn drop_row(&self, from: usize, to: usize) -> bool {
        (self.member_at(from.cast_signed())).is_some_and(|dragged| self.move_before(dragged.id, to))
    }

    /// The titles of the menu of "+" and whether each is enabled.
    pub(crate) fn plus_menu(&self) -> Vec<(String, bool)> {
        let menu = menus::new_workspace_menu(self);
        menu.update();
        menu.itemArray()
            .iter()
            .filter(|item| !item.isSeparatorItem())
            .map(|item| (item.title().to_string(), item.isEnabled()))
            .collect()
    }

    /// The context menu of row `row`, as a right click on it opens it.
    fn context_menu(&self, row: usize) -> Retained<NSMenu> {
        let menu = NSMenu::new(self.mtm());
        self.fill_context_menu(&menu, isize::try_from(row).unwrap_or(-1));
        menu
    }

    pub(crate) fn context_items(&self, row: usize) -> Vec<String> {
        let menu = self.context_menu(row);
        menu.itemArray()
            .iter()
            .filter(|item| !item.isSeparatorItem())
            .map(|item| item.title().to_string())
            .collect()
    }

    /// Chooses `title` in the context menu of row `row`, as the user does; whether it has that item.
    pub(crate) fn press_context_item(&self, row: usize, title: &str) -> bool {
        let menu = self.context_menu(row);
        let index = menu.indexOfItemWithTitle(&ns(title));
        if index < 0 {
            return false;
        }
        menu.performActionForItemAtIndex(index);
        true
    }

    pub(crate) fn has_plus(&self) -> bool {
        self.ui().header.arrangedSubviews().count() == 1
    }
}
