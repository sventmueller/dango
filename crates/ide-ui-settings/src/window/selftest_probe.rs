//! The self-test's hooks of `window.rs`.

use super::*;

impl Sidebar {
    /// Builds every page, as a scenario reads pages it did not open.
    pub(crate) fn build_all(&self) {
        self.ivars().pages.iter().for_each(Page::build);
    }

    /// The controller that shows one page at a time.
    pub(crate) fn tabs(&self) -> &NSTabViewController {
        &self.ivars().tabs
    }

    pub(crate) fn table(&self) -> Option<&NSTableView> {
        self.ivars().table.get().map(|table| &**table)
    }
}
