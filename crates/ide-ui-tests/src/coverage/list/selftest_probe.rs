//! The self-test's hooks of `list.rs`.

use super::*;

impl CoverageList {
    /// Each row's file and share as the list writes them, while its section shows, for the self-test.
    pub(crate) fn shown_rows(&self) -> Option<Vec<(String, String)>> {
        let shown = self
            .ivars()
            .section
            .borrow()
            .as_ref()
            .is_some_and(|section| !section.isHidden());
        shown.then(|| {
            self.ivars()
                .rows
                .borrow()
                .iter()
                .map(|row| (row.label.clone(), percent(row.percent)))
                .collect()
        })
    }
}
