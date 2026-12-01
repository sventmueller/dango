//! What the self-test reads from and does with the workspaces panel, kept out of its production code.

#[allow(
    unused_imports,
    reason = "the parts moved here use only some of their module's names"
)]
use super::*;
use objc2_app_kit::NSAccessibility;

impl WorkspacesPanel {
    /// The rows' titles and second lines as their cells show them, the one that shows marked with "*".
    pub(crate) fn row_texts(&self) -> Vec<String> {
        self.ivars()
            .rows
            .borrow()
            .iter()
            .map(|row| {
                let cell = rows::cell(self.mtm(), row, self.branch(row));
                let label = cell.accessibilityLabel().map(|l| l.to_string()).unwrap_or_default();
                if row.shown { format!("*{label}") } else { label }
            })
            .collect()
    }

    /// Clicks row `row`, as the user does.
    pub(crate) fn click_row(&self, row: usize) {
        if let Some(target) = self.member_at(isize::try_from(row).unwrap_or(-1)) {
            workspaces::show(&target);
        }
    }

    /// Drops row `from` before row `to`, as dragging does.
    pub(crate) fn drop_row(&self, from: usize, to: usize) -> bool {
        self.move_row(from, to)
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

    /// Whether the title row shows "+".
    pub(crate) fn has_plus(&self) -> bool {
        self.ui().header.arrangedSubviews().count() == 1
    }
}
