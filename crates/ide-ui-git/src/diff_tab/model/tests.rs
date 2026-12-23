use std::path::{Path, PathBuf};

use ide_git::{Change, CommitId, Conflict, EntryKind, FileDiff, FileState, Hunk, Line, LineKind, StatusEntry};

use super::*;
use crate::work::At;

fn line(kind: LineKind, text: &str) -> Line {
    Line {
        kind,
        old_number: Some(1),
        new_number: Some(1),
        content: text.as_bytes().to_vec(),
        missing_newline: false,
    }
}

fn diff(lines: &[(LineKind, &str)]) -> FileDiff {
    FileDiff {
        old_path: Some("a.rs".into()),
        new_path: Some("a.rs".into()),
        change: Change::Modified,
        old_mode: None,
        new_mode: None,
        binary: false,
        hunks: vec![Hunk {
            old_start: 3,
            old_count: 2,
            new_start: 3,
            new_count: 2,
            section: "fn main()".into(),
            lines: lines.iter().map(|&(kind, text)| line(kind, text)).collect(),
        }],
    }
}

fn show(state: &mut State, diff: Option<FileDiff>) -> bool {
    state.show(diff, Inline::default())
}

fn hash() -> CommitId {
    CommitId::parse(&"abcdef0123".repeat(4)).unwrap()
}

fn entry(kind: EntryKind, index: FileState, worktree: FileState) -> StatusEntry {
    StatusEntry {
        path: PathBuf::from("a.rs"),
        kind,
        index,
        worktree,
        submodule: None,
    }
}

#[test]
fn a_read_while_one_runs_waits_and_follows_it_once() {
    let mut state = State::default();
    let first = state.begin_load(Source::default()).unwrap();
    assert!(state.begin_load(Source::default()).is_none());
    assert!(state.begin_load(Source::default()).is_none());
    assert_eq!(state.end_load(&first, Source::default()), Some(true));
    let second = state.begin_load(Source::default()).unwrap();
    assert_eq!(state.end_load(&second, Source::default()), Some(false));
}

#[test]
fn a_diff_read_before_the_trust_changed_is_not_shown() {
    let trusted = || {
        At {
            policy: ide_git::Policy::Trusted,
            place: ide_git::Where::Here,
        }
        .source("/r".as_ref())
    };
    let mut state = State::default();
    let first = state.begin_load(Source::default()).unwrap();
    assert_eq!(state.end_load(&first, trusted()), None);
    assert!(!state.is_loading(), "it is read anew");
    let second = state.begin_load(trusted()).unwrap();
    assert_eq!(state.end_load(&first, trusted()), None);
    assert_eq!(state.end_load(&second, trusted()), Some(false));
}

#[test]
fn a_read_that_could_not_be_queued_lets_the_next_start() {
    let mut state = State::default();
    assert!(state.begin_load(Source::default()).is_some());
    state.load_not_queued();
    assert!(state.begin_load(Source::default()).is_some());
}

#[test]
fn the_same_diff_twice_leaves_the_table_alone() {
    let mut state = State::default();
    let shown = diff(&[(LineKind::Added, "x")]);
    assert!(show(&mut state, Some(shown.clone())));
    assert_eq!(state.rows.len(), 2);
    assert!(!show(&mut state, Some(shown)));
    assert!(show(&mut state, None));
    assert!(state.rows.is_empty());
}

#[test]
fn the_first_answer_shows_even_when_there_is_no_diff() {
    let mut state = State::default();
    assert!(show(&mut state, None));
    assert!(!show(&mut state, None));
}

#[test]
fn only_one_hunk_action_runs_at_a_time_and_none_without_a_diff() {
    let mut state = State::default();
    assert!(state.begin_hunk().is_none());
    show(&mut state, Some(diff(&[(LineKind::Added, "x")])));
    assert!(state.begin_hunk().is_some());
    assert!(state.begin_hunk().is_none());
    state.end_hunk();
    assert!(state.begin_hunk().is_some());
}

#[test]
fn rows_outside_the_table_and_hunk_headers_have_no_line_kind() {
    let mut state = State::default();
    show(
        &mut state,
        Some(diff(&[(LineKind::Context, "a"), (LineKind::Removed, "b")])),
    );
    assert_eq!(state.line_kind(0), None);
    assert_eq!(state.line_kind(1), Some(LineKind::Context));
    assert_eq!(state.line_kind(2), Some(LineKind::Removed));
    assert_eq!(state.line_kind(3), None);
    assert_eq!(state.line_kind(-1), None);
    assert_eq!(state.row(-1), None);
}

#[test]
fn copying_keeps_markers_and_hunk_headers_of_the_selected_rows_only() {
    let mut state = State::default();
    show(
        &mut state,
        Some(diff(&[
            (LineKind::Context, "a"),
            (LineKind::Added, "b"),
            (LineKind::Removed, "c"),
        ])),
    );
    assert_eq!(
        state.selection_text(|row| row != 1),
        "@@ -3,2 +3,2 @@ fn main()\n+b\n−c\n"
    );
    assert_eq!(state.selection_text(|_| false), "");
}

#[test]
fn copying_without_a_diff_gives_nothing() {
    assert_eq!(State::default().selection_text(|_| true), "");
}

#[test]
fn each_side_and_source_of_a_file_has_its_own_tab() {
    let path = Path::new("src/a.rs");
    let keys = [
        key(path, true),
        key(path, false),
        commit_key(&hash(), path),
        stash_key(&hash(), path),
    ];
    for (i, a) in keys.iter().enumerate() {
        assert!(keys.iter().skip(i + 1).all(|b| a != b), "{a}");
        assert!(a.ends_with("src/a.rs"));
    }
}

#[test]
fn a_tab_is_named_after_the_file_and_a_hash_after_its_first_seven_digits() {
    assert_eq!(file_name(Path::new("src/deep/a.rs")), "a.rs");
    assert_eq!(file_name(Path::new("/")), "/");
    assert_eq!(short(&hash()), "abcdef0");
}

#[test]
fn a_file_has_a_side_where_it_changed_and_new_or_conflicted_files_show_unstaged() {
    use FileState::{Modified, Unmodified};
    let ordinary = entry(EntryKind::Ordinary, Modified, Unmodified);
    assert!(has_side(&ordinary, true));
    assert!(!has_side(&ordinary, false));
    let untracked = entry(EntryKind::Untracked, Unmodified, Unmodified);
    assert!(has_side(&untracked, false));
    assert!(!has_side(&untracked, true));
    let conflict = entry(EntryKind::Unmerged(Conflict::AddedByUs), Unmodified, Unmodified);
    assert!(has_side(&conflict, false));
    assert!(!has_side(&conflict, true));
}
