use std::path::Path;

use ide_git::{Change, FileDiff, Hunk, Line, LineKind};

use super::*;
use crate::review::model::{HUNK_CAP, ReviewHunk};

fn hunk(lines: usize) -> Hunk {
    Hunk {
        old_start: 1,
        old_count: 1,
        new_start: 1,
        new_count: 1,
        section: String::new(),
        lines: (0..lines)
            .map(|_| Line {
                kind: LineKind::Added,
                old_number: None,
                new_number: Some(1),
                content: b"x".to_vec(),
                missing_newline: false,
            })
            .collect(),
    }
}

fn file(path: &str, hunks: &[usize]) -> ReviewFile {
    let entries = (0..hunks.len())
        .map(|h| ReviewHunk::new(format!("{path}#{h}"), true, vec![format!("note of {h}")]))
        .collect();
    let diff = FileDiff {
        old_path: Some(path.into()),
        new_path: Some(path.into()),
        change: Change::Modified,
        old_mode: None,
        new_mode: None,
        binary: false,
        hunks: hunks.iter().map(|&lines| hunk(lines)).collect(),
    };
    ReviewFile::new(diff, entries, false)
}

fn review() -> State {
    let mut state = State::default();
    state.update(vec![file("a.rs", &[1, 2]), file("b.rs", &[1])]);
    state
}

#[test]
fn hunks_are_toggled_by_their_number_across_files() {
    let mut state = review();
    assert_eq!(state.toggle_hunk(2, false).as_deref(), Some("b.rs#0"));
    assert!(!state.files[1].hunks[0].accepted());
    assert!(state.files[0].hunks.iter().all(ReviewHunk::accepted));
    assert_eq!(state.toggle_hunk(3, false), None);
}

#[test]
fn a_disabled_review_keeps_its_checkboxes() {
    let mut state = review();
    assert!(state.set_enabled(false));
    assert!(!state.set_enabled(false));
    assert_eq!(state.toggle_hunk(0, false), None);
    assert_eq!(state.mark_viewed(0, true), None);
    assert!(state.files[0].hunks[0].accepted());
    assert!(!state.files[0].viewed);
}

#[test]
fn a_file_looked_through_shuts_and_opens_again_when_taken_back() {
    let mut state = review();
    let before = state.rows.len();
    assert_eq!(state.mark_viewed(0, true).as_deref(), Some(Path::new("a.rs")));
    let (start, gone, come) = state.relayout();
    assert_eq!((start, come), (1, 0));
    assert!(gone > 0);
    assert_eq!(state.rows.len(), before - gone);
    assert_eq!(state.header_of(1), Some(1));
    state.mark_viewed(0, false);
    state.relayout();
    assert_eq!(state.rows.len(), before);
}

#[test]
fn the_review_is_done_once_every_file_was_looked_through() {
    let mut state = review();
    state.mark_viewed(0, true);
    assert!(!state.all_viewed());
    state.mark_viewed(1, true);
    assert!(state.all_viewed());
}

#[test]
fn opening_and_shutting_names_whether_the_file_exists() {
    let mut state = review();
    assert!(state.set_open(1, false));
    assert!(state.shown.collapsed.contains(Path::new("b.rs")));
    assert!(state.set_open(1, true));
    assert!(state.shown.collapsed.is_empty());
    assert!(!state.set_open(7, false));
}

#[test]
fn a_long_hunk_shows_in_full_on_request() {
    let mut state = State::default();
    state.update(vec![file("long.rs", &[HUNK_CAP + 5])]);
    assert!(state.rows.iter().any(|row| matches!(row, Row::More(..))));
    assert!(state.show_full(0));
    state.relayout();
    assert!(!state.rows.iter().any(|row| matches!(row, Row::More(..))));
    assert!(!state.show_full(1));
}

#[test]
fn new_flags_keep_the_rows_and_new_files_build_them_anew() {
    let mut state = review();
    let mut flagged = vec![file("a.rs", &[1, 2]), file("b.rs", &[1])];
    flagged[0].viewed = true;
    assert!(state.update(flagged));
    assert!(!state.update(vec![file("c.rs", &[1])]));
    assert_eq!(state.header_of(0), Some(0));
    assert_eq!(state.header_of(1), None);
}

#[test]
fn rows_tell_their_hunk_number_line_kind_and_note() {
    let state = review();
    let hunk_rows: Vec<Row> = state
        .rows
        .iter()
        .copied()
        .filter(|row| matches!(row, Row::Hunk(..)))
        .collect();
    assert!(state.is_ordinal(hunk_rows[2], 2));
    assert!(!state.is_ordinal(hunk_rows[1], 2));
    assert!(!state.is_ordinal(Row::File(0), 0));
    let line = state.rows.iter().position(|row| matches!(row, Row::Line(..))).unwrap();
    assert_eq!(state.line_kind(isize::try_from(line).unwrap()), Some(LineKind::Added));
    assert_eq!(state.line_kind(0), None);
    assert_eq!(state.row(-1), None);
    assert_eq!(state.note(0, 1, 0), Some("note of 1"));
    assert_eq!(state.note(0, 1, 1), None);
}

#[test]
fn a_locked_hunk_keeps_its_state() {
    let mut state = State::default();
    let mut files = vec![file("a", &[1, 1])];
    files[0].hunks[1] = ReviewHunk::new("a#1".into(), false, vec![]).with_locked(true);
    state.update(files);
    assert_eq!(state.toggle_hunk(1, true), None);
    assert!(!state.files[0].hunks[1].accepted());
    assert_eq!(state.toggle_hunk(0, false).as_deref(), Some("a#0"));
}

#[test]
fn an_excerpt_opens_in_place_of_the_lines_and_shuts_again() {
    let mut state = State::default();
    state.update(vec![file("a", &[2]), file("b", &[1])]);
    let line = state.rows.iter().position(|r| *r == Row::Line(0, 0, 1)).unwrap();
    assert_eq!(state.hunk_at(isize::try_from(line).unwrap()), Some((0, 0)));
    assert_eq!(state.hunk_at(0), None, "a file's header belongs to no hunk");
    assert_eq!(state.set_excerpt(0, 0, true).as_deref(), Some(Path::new("a")));
    assert!(state.has_excerpt(0, 0) && !state.has_excerpt(1, 0));
    state.relayout();
    assert!(state.rows.contains(&Row::Excerpt(0, 0)));
    assert!(!state.rows.iter().any(|r| matches!(r, Row::Line(0, 0, _))));
    assert_eq!(state.set_excerpt(0, 3, true), None);
    state.set_excerpt(0, 0, false);
    state.relayout();
    assert!(!state.rows.contains(&Row::Excerpt(0, 0)));
}
