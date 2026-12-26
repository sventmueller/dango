//! The self-test's hooks of `compare.rs`.

use super::*;

/// The text of the comparison tab for `path`, for the self-test.
pub(crate) fn shown(path: &Path) -> Option<String> {
    under(&format!("compare:{}", path.display()))
}

/// The text of the tab that compares the files `old` and `new`, for the self-test.
pub(crate) fn shown_files(old: &Path, new: &Path) -> Option<String> {
    under(&files::key(old, new))
}

fn under(key: &str) -> Option<String> {
    crate::host::state()
        .editor()
        .comparisons
        .shown
        .borrow()
        .iter()
        .find(|(k, _)| k == key)
        .and_then(|(_, view)| view.load())
        .map(|view| view.string().to_string())
}
