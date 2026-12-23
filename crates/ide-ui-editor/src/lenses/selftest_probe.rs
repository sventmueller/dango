//! What the self-test reads of the code lenses of `lenses.rs` (E372).

use objc2::DefinedClass;

use crate::view::EditorTextView;

/// The rows of code lenses `view` shows: the line each stands above, counted from 0, and the titles of its lenses.
pub fn lens_rows(view: &EditorTextView) -> Vec<(usize, Vec<String>)> {
    let lenses = view.ivars().added.lenses.borrow();
    (lenses.rows.iter())
        .map(|row| (row.line, row.parts.iter().map(|part| part.title.clone()).collect()))
        .collect()
}
