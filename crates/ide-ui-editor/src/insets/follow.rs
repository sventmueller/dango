//! How the insets and their gaps stay on their text while it changes, also through edits that came while they were in use.

use std::ops::Range;

use ide_document::Change;
use objc2::{DefinedClass, sel};

use super::{Insets, publish};
use crate::view::EditorTextView;

/// Moves an offset with an edit; false when the edit replaced the character before it, which the inset belonged to.
fn follow_point(at: &mut usize, change: &Change) -> bool {
    let old = &change.utf16;
    if *at <= old.start {
        return true;
    }
    if *at <= old.end {
        return false;
    }
    *at = *at - (old.end - old.start) + change.text_utf16;
    true
}

/// Moves a kerned code point with an edit; false when the edit replaced it.
fn follow_range(range: &mut Range<usize>, change: &Change) -> bool {
    let old = &change.utf16;
    if range.end <= old.start {
        return true;
    }
    if range.start >= old.end {
        let shift = |x: usize| x - (old.end - old.start) + change.text_utf16;
        *range = shift(range.start)..shift(range.end);
        return true;
    }
    false
}

/// Keeps the insets on their text while it changes; an inset whose character went goes too, until its layer sets it
/// again.
pub(crate) fn shift(view: &EditorTextView, change: &Change) {
    follow(view, Some(change));
}

/// Moves the insets with the changes that waited for them, and with `change`.
pub(super) fn follow(view: &EditorTextView, change: Option<&Change>) {
    let added = &view.ivars().added;
    if !added.late_insets.follow(&added.insets, change, follow_change) {
        crate::editors::once_free(view, |view| follow(view, None));
        return;
    }
    {
        let state = added.insets.borrow();
        if state.layers.is_empty() && state.kerned.is_empty() && state.sweep.is_none() {
            return;
        }
        publish(view, &state.kerned);
    }
    view.later(sel!(ideInsets), 0.0);
    view.ivars().around.overlay.redraw();
}

fn follow_change(state: &mut Insets, change: &Change) {
    if state.layers.is_empty() && state.kerned.is_empty() {
        return;
    }
    for (_, insets) in &mut state.layers {
        insets.retain_mut(|inset| follow_point(&mut inset.at, change));
    }
    state.layers.retain(|(_, insets)| !insets.is_empty());
    state
        .kerned
        .retain_mut(|kerned| follow_range(&mut kerned.range, change));
    let added = change.utf16.start..change.utf16.start + change.text_utf16;
    state.sweep = Some(match state.sweep.take() {
        Some(sweep) => sweep.start.min(added.start)..sweep.end.max(added.end),
        None => added,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(utf16: Range<usize>, text: &str) -> Change {
        let point = ide_document::Point {
            line: 0,
            utf8: 0,
            utf16: 0,
            utf32: 0,
        };
        Change {
            revision: ide_document::Revision::new(1),
            bytes: utf16.clone(),
            utf16,
            start: point,
            old_end: point,
            new_end: point,
            text_utf16: text.encode_utf16().count(),
            text: text.into(),
        }
    }

    #[test]
    fn an_offset_follows_edits_and_goes_with_its_character() {
        let mut at = 5;
        assert!(
            follow_point(&mut at, &change(5..5, "yz")),
            "typing at the gap keeps it before the typing"
        );
        assert_eq!(at, 5);
        assert!(follow_point(&mut at, &change(0..0, "ab")));
        assert_eq!(at, 7);
        assert!(
            !follow_point(&mut at, &change(6..7, "")),
            "the character before it went"
        );
        let mut at = 5;
        assert!(
            follow_point(&mut at, &change(5..9, "")),
            "text after it does not matter"
        );
        assert_eq!(at, 5);
    }

    #[test]
    fn a_kerned_code_point_follows_edits_and_goes_when_replaced() {
        let mut range = 4..5;
        assert!(follow_range(&mut range, &change(5..5, "x")));
        assert_eq!(range, 4..5);
        assert!(
            follow_range(&mut range, &change(4..4, "ab")),
            "typing before it moves it"
        );
        assert_eq!(range, 6..7);
        assert!(!follow_range(&mut range, &change(6..7, "q")));
    }
}
