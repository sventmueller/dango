//! The self-test's hooks of `compare.rs`.

use super::*;
use crate::State;

/// The text of the comparison tab for `path`, for the self-test.
pub(crate) fn shown(cx: &State, path: &Path) -> Option<String> {
    under(cx, &format!("compare:{}", path.display()))
}

pub(crate) fn shown_files(cx: &State, old: &Path, new: &Path) -> Option<String> {
    under(cx, &files::key(old, new))
}

fn under(cx: &State, key: &str) -> Option<String> {
    cx.editor()
        .comparisons
        .shown
        .borrow()
        .iter()
        .find(|(k, _)| k == key)
        .and_then(|(_, view)| view.load())
        .map(|view| view.string().to_string())
}
