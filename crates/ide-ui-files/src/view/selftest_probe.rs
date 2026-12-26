//! The self-test's hooks of `view.rs`.

use super::*;

impl FileTreeSource {
    /// The row of `path` in `view`, -1 if it shows none.
    pub(crate) fn row_of(&self, view: &NSOutlineView, path: &Path) -> isize {
        let line = Line::Entry(path.to_path_buf());
        self.ivars().tree.row_of(view, &line).map_or(-1, usize::cast_signed)
    }
}
