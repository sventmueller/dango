//! What the self-test reads from the git-conflict bar of `git.rs`, kept out of its production code.

use super::*;

/// Whether each git conflict place of `view` is open, with the UTF-16 offset it starts at while it is; `None` without
/// the bar.
pub(crate) fn git_places(view: &EditorTextView) -> Option<Vec<(bool, usize)>> {
    let state = view.ivars().file.conflict.borrow();
    let Some(State::Git(resolving)) = state.as_ref() else {
        return None;
    };
    let places = resolving.model.places().iter();
    Some(
        places
            .map(|place| (place.state == PlaceState::Open, place.utf16.start))
            .collect(),
    )
}
