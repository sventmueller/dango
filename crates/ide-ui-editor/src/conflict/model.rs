//! What the bar about a file changed on disk decides without a view: what it is about, which conflict marker comes
//! next, and where the selection and the scroll position go when the file's version replaces the text.

use std::ops::Range;

use ide_document::{Change, ReadOnly};
use splat_i18n::{t, tf};

use super::State;

/// What the bar shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Notice {
    /// Why the editor takes no typing, without buttons.
    ReadOnly,
    /// The file changed outside, with the ways to settle it.
    Changed,
    /// This many conflicts a merge marked, with the ways to step through them.
    Marked(usize),
    /// git left the file with conflicts, with the choices for the place at the caret.
    Git,
    /// The file is gone, with saving and closing.
    Removed,
}

/// What the bar shows for `state`; without one, a large file or one in `read_only` the user cannot otherwise tell
/// apart from an editable one still gets its reason.
pub(super) fn notice(state: Option<&State>, large: bool, read_only: Option<ReadOnly>) -> Option<Notice> {
    match state {
        None if large || read_only.is_some_and(unexplained) => Some(Notice::ReadOnly),
        None => None,
        Some(State::Changed(_)) => Some(Notice::Changed),
        Some(State::Marked(count)) => Some(Notice::Marked(*count)),
        Some(State::Git(_)) => Some(Notice::Git),
        Some(State::Removed) => Some(Notice::Removed),
    }
}

/// Whether nothing but the bar says why a document of `why` takes no typing.
fn unexplained(why: ReadOnly) -> bool {
    matches!(why, ReadOnly::Binary | ReadOnly::Undecodable | ReadOnly::Protected)
}

/// Whether saving the file settles what the bar is about.
pub(super) fn settled_by_saving(state: Option<&State>) -> bool {
    matches!(state, Some(State::Changed(_) | State::Removed))
}

/// What the question before the text of the gone file `name` goes says, its message and what is lost: the user's own
/// changes, or without them the file's last copy.
pub(super) fn discard_texts(name: &str, own_changes: bool) -> (String, &'static str) {
    if own_changes {
        (
            tf("Ungesicherte Änderungen an „{}“ verwerfen?", &[name]),
            t("Ohne Sichern gehen deine Änderungen verloren."),
        )
    } else {
        (
            tf("„{}“ wurde gelöscht. Inhalt verwerfen?", &[name]),
            t("Dieser Editor hält die letzte Kopie der Datei. „Sichern“ stellt sie wieder her."),
        )
    }
}

/// The conflict marker at a byte of `marks`, ascending, that follows `caret`, or precedes it, wrapping around.
pub(super) fn next_mark(marks: &[usize], caret: usize, forward: bool) -> Option<usize> {
    let found = if forward {
        marks.iter().find(|&&at| at > caret).or_else(|| marks.first())
    } else {
        marks.iter().rev().find(|&&at| at < caret).or_else(|| marks.last())
    };
    found.copied()
}

/// `range` carried along `changes`, made one after the other.
pub(super) fn carried(mut range: Range<usize>, changes: &[Change]) -> Range<usize> {
    for change in changes {
        change.carry(&mut range);
    }
    range
}

/// `selection` carried along `changes`; a caret stays a caret even where an edit took the text around it.
pub(super) fn carried_selection(selection: Range<usize>, changes: &[Change]) -> Range<usize> {
    let caret = selection.is_empty();
    let mut selection = carried(selection, changes);
    if caret {
        selection.end = selection.start;
    }
    selection
}

/// Where the clip view scrolls so that the first line on screen, at height `was` while `shown` was the top on screen
/// and at `is` now, stays where it was, within a text `content` high in a clip view `clip` high.
pub(super) fn kept_scroll(shown: f64, was: f64, is: f64, content: f64, clip: f64) -> f64 {
    let most = (content - clip).max(0.0);
    (shown + is - was).clamp(0.0, most)
}

/// Whether a clip view scrolled to `at` must scroll to `wanted`, beyond what rounding moves.
pub(super) fn must_scroll(at: f64, wanted: f64) -> bool {
    (at - wanted).abs() > 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(utf16: Range<usize>, text: &str) -> Change {
        let point = ide_document::Point::default();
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
    fn a_quiet_editor_shows_no_bar_unless_its_file_cannot_be_typed_in_for_a_hidden_reason() {
        assert_eq!(notice(None, false, None), None);
        assert_eq!(notice(None, true, None), Some(Notice::ReadOnly), "a large file");
        for why in [ReadOnly::Binary, ReadOnly::Undecodable, ReadOnly::Protected] {
            assert_eq!(notice(None, false, Some(why)), Some(Notice::ReadOnly), "{why:?}");
        }
        for why in [ReadOnly::Requested, ReadOnly::Copy, ReadOnly::LongLines] {
            assert_eq!(notice(None, false, Some(why)), None, "{why:?} says so elsewhere");
        }
    }

    #[test]
    fn a_conflict_or_a_gone_file_outranks_the_read_only_reason() {
        let marked = State::Marked(3);
        assert_eq!(
            notice(Some(&marked), true, Some(ReadOnly::Binary)),
            Some(Notice::Marked(3))
        );
        assert_eq!(notice(Some(&State::Removed), false, None), Some(Notice::Removed));
    }

    #[test]
    fn saving_settles_a_gone_file_but_not_marked_conflicts() {
        assert!(settled_by_saving(Some(&State::Removed)));
        assert!(!settled_by_saving(Some(&State::Marked(1))));
        assert!(!settled_by_saving(None));
    }

    #[test]
    fn the_question_about_a_gone_file_is_about_the_users_changes_where_there_are_some() {
        let (message, lost) = discard_texts("a.txt", true);
        assert_eq!(message, tf("Ungesicherte Änderungen an „{}“ verwerfen?", &["a.txt"]));
        assert_eq!(lost, t("Ohne Sichern gehen deine Änderungen verloren."));
        let (message, lost) = discard_texts("a.txt", false);
        assert_eq!(message, tf("„{}“ wurde gelöscht. Inhalt verwerfen?", &["a.txt"]));
        assert_eq!(
            lost,
            t("Dieser Editor hält die letzte Kopie der Datei. „Sichern“ stellt sie wieder her.")
        );
    }

    #[test]
    fn the_next_conflict_follows_the_caret_and_wraps_to_the_first() {
        let marks = [10, 40, 90];
        assert_eq!(next_mark(&marks, 0, true), Some(10));
        assert_eq!(next_mark(&marks, 10, true), Some(40), "the one under the caret is done");
        assert_eq!(next_mark(&marks, 95, true), Some(10));
    }

    #[test]
    fn the_previous_conflict_precedes_the_caret_and_wraps_to_the_last() {
        let marks = [10, 40, 90];
        assert_eq!(next_mark(&marks, 50, false), Some(40));
        assert_eq!(next_mark(&marks, 40, false), Some(10));
        assert_eq!(next_mark(&marks, 5, false), Some(90));
    }

    #[test]
    fn no_markers_leave_nothing_to_go_to() {
        assert_eq!(next_mark(&[], 3, true), None);
        assert_eq!(next_mark(&[], 3, false), None);
    }

    #[test]
    fn a_selection_moves_with_the_text_the_file_put_before_it() {
        let changes = [change(0..0, "abc"), change(20..25, "x")];
        assert_eq!(carried_selection(5..8, &changes), 8..11);
    }

    #[test]
    fn a_caret_inside_replaced_text_stays_a_caret() {
        assert_eq!(carried_selection(6..6, &[change(4..10, "new")]), 4..4);
        assert_eq!(
            carried_selection(5..8, &[change(4..10, "new")]),
            4..7,
            "a selection takes the new text"
        );
    }

    #[test]
    fn the_first_line_on_screen_stays_where_it_was() {
        assert!((kept_scroll(100.0, 140.0, 180.0, 2000.0, 500.0) - 140.0).abs() < f64::EPSILON);
        assert!(
            (kept_scroll(100.0, 140.0, 20.0, 2000.0, 500.0) - 0.0).abs() < f64::EPSILON,
            "not above the top"
        );
        assert!(
            (kept_scroll(1400.0, 1420.0, 1520.0, 2000.0, 500.0) - 1500.0).abs() < f64::EPSILON,
            "not below the end"
        );
        assert!(
            (kept_scroll(0.0, 0.0, 50.0, 300.0, 500.0) - 0.0).abs() < f64::EPSILON,
            "a short text never scrolls"
        );
    }

    #[test]
    fn half_a_point_is_no_reason_to_scroll() {
        assert!(!must_scroll(100.0, 100.5));
        assert!(must_scroll(100.0, 100.6));
    }
}
