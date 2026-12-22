//! What the self-test reads from and does with the parts of `panel.rs`, kept out of its production code.

use std::path::Path;

use objc2::DefinedClass;

use super::FileTree;

impl FileTree {
    /// How many rows the tree shows.
    pub(crate) fn row_count(&self) -> isize {
        self.0.outline().map_or(0, |view| view.numberOfRows())
    }

    /// Selects the row of `path`, as a click on it does.
    pub(crate) fn select(&self, path: &Path) {
        let Some(view) = self.0.outline() else { return };
        if let Ok(row) = usize::try_from(self.0.row_of(&view, path)) {
            view.selectRowIndexes_byExtendingSelection(&objc2_foundation::NSIndexSet::indexSetWithIndex(row), false);
        }
    }

    /// Clicks the row of `path`, twice for a double click, as the mouse does; whether the tree shows a row for it.
    pub(crate) fn click(&self, path: &Path, double: bool) -> bool {
        let Some(view) = self.0.outline() else { return false };
        let row = self.0.row_of(&view, path);
        self.0.row_clicked(&view, row);
        if double {
            self.0.row_double_clicked(&view, row);
        }
        row >= 0
    }

    /// The titles of the menu an Option-Shift click on a file opens, for the panes `panes`.
    pub(crate) fn pane_menu_titles(&self, panes: &[(usize, Option<String>)]) -> Vec<String> {
        let menu = self.0.pane_menu(panes);
        menu.itemArray()
            .iter()
            .filter(|item| !item.isSeparatorItem())
            .map(|item| item.title().to_string())
            .collect()
    }

    /// Clicks the row of `path` with Option, without Shift, which opens a file beside the document in front; whether
    /// the click took a file.
    pub(crate) fn option_click(&self, path: &Path) -> bool {
        let Some(view) = self.0.outline() else { return false };
        self.0.row_alt_clicked(&view, self.0.row_of(&view, path), false)
    }

    /// Picks the pane numbered `number` from the Option-Shift menu of the file `path`, or 0 for a window tab.
    pub(crate) fn choose_pane(&self, path: &Path, number: isize) {
        let _ =
            self.0
                .ivars()
                .model
                .borrow_mut()
                .open_menu(Some(path), Some(ide_project::files_panel::Kind::File), &[]);
        self.0.open_in_chosen_pane(number);
    }
}
