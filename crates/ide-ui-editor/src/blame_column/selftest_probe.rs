//! The self-test's hooks of `blame_column.rs`.

use super::*;

/// The entries the column of `view` shows on screen, as their first line and text; none without the column.
pub fn shown(view: &EditorTextView) -> Vec<(usize, String)> {
    column_of(view).map(|column| column.shown()).unwrap_or_default()
}

impl BlameColumn {
    fn shown(&self) -> Vec<(usize, String)> {
        self.ivars()
            .editor
            .load()
            .map(|editor| self.entries(&editor).into_iter().map(|e| (e.line, e.text)).collect())
            .unwrap_or_default()
    }
}
