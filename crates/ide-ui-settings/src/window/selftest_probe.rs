//! The self-test's hooks of `window.rs`.

use super::*;

impl Sidebar {
    /// The controller that shows one page at a time.
    pub(crate) fn tabs(&self) -> &NSTabViewController {
        &self.ivars().tabs
    }

    /// The sidebar's list.
    pub(crate) fn table(&self) -> Option<&NSTableView> {
        self.ivars().table.get().map(|table| &**table)
    }
}
