//! What the self-test reads from and does with the parts of `stored_rules.rs`, kept out of its production code.

use super::*;

impl StoredRules {
    /// The rows as the list shows them: project, rule, where it applies.
    pub(crate) fn cells(&self) -> Vec<Vec<String>> {
        self.ivars()
            .rows
            .borrow()
            .iter()
            .map(|row| Vec::from(row_cells(row)))
            .collect()
    }

    /// Selects the row `row` and removes its rule, as the user does, for the self-test.
    pub(crate) fn remove_row(&self, row: usize) {
        if let Some(table) = self.ivars().table.get() {
            table.selectRowIndexes_byExtendingSelection(&objc2_foundation::NSIndexSet::indexSetWithIndex(row), false);
        }
        self.remove_selected();
    }

    /// Reads the rules again, as the window does when it comes to the front.
    pub(crate) fn read_again(&self) {
        self.reload();
    }

    /// Scrolls the Agents tab to the section's last line, for the self-test's picture.
    pub(crate) fn reveal_end(&self) {
        if let Some(end) = self.ivars().end.get() {
            end.scrollRectToVisible(end.bounds());
        }
    }
}
