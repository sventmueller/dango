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

fn trusted() -> Source {
    At {
        policy: ide_git::Policy::Trusted,
        place: ide_git::Where::Here,
    }
    .source("/r".as_ref())
}

/// A read of the version `asked` from `source` that brings a diff.
fn read(state: &mut State, asked: Option<Version>, source: &Source) {
    let ticket = state.begin_load(source.clone()).unwrap();
    assert_eq!(state.end_load(&ticket, source.clone()), Some(false));
    state.arrived(asked);
    show(state, Some(diff(&[(LineKind::Added, "x")])));
}

#[test]
fn the_diff_of_a_commit_is_read_again_only_for_another_source_or_version_or_after_a_failure() {
    let mut state = State::default();
    let (untrusted, asked) = (Source::default(), version("a"));
    assert!(state.changed(true, None, &untrusted, true), "nothing was read yet");
    let ticket = state.begin_load(untrusted.clone()).unwrap();
    assert!(!state.changed(true, None, &untrusted, true), "it is read already");
    assert_eq!(state.end_load(&ticket, untrusted.clone()), Some(false));
    state.missed(None);
    assert!(state.changed(true, None, &untrusted, true), "the read failed");
    read(&mut state, None, &untrusted);
    assert!(!state.changed(true, None, &untrusted, true));
    assert!(!state.changed(true, None, &untrusted, false));
    assert!(!state.is_stale());
    assert!(state.changed(true, None, &trusted(), true));
    assert!(state.changed(true, asked.as_ref(), &untrusted, true));
    read(&mut state, asked.clone(), &trusted());
    assert!(!state.changed(true, asked.as_ref(), &trusted(), true));
}

#[test]
fn a_diff_of_the_working_tree_out_of_view_is_read_once_it_shows() {
    let mut state = State::default();
    let source = Source::default();
    read(&mut state, None, &source);
    assert!(state.changed(false, None, &source, true) && !state.is_stale());
    assert!(!state.changed(false, None, &source, false));
    assert!(state.is_stale());
    read(&mut state, None, &source);
    assert!(!state.is_stale());

    let running = state.begin_load(source.clone()).unwrap();
    assert!(!state.changed(false, None, &source, false));
    assert_eq!(state.end_load(&running, source.clone()), Some(false));
    assert!(state.is_stale(), "the read may have come before the change");
    assert!(state.begin_load(source).is_some() && !state.is_stale());
}

#[test]
fn a_diff_read_before_the_trust_changed_is_not_shown() {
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

fn version(commit: &str) -> Option<Version> {
    Some(Version {
        commit: CommitId::parse(&commit.repeat(40)).unwrap(),
        file: ChangedFile {
            path: "a.rs".into(),
            change: Change::Modified,
            from: None,
        },
    })
}

#[test]
fn a_version_that_could_not_be_read_takes_the_diff_of_the_one_before_off_view() {
    let shown = diff(&[(LineKind::Added, "x")]);
    let mut state = State::default();
    assert!(!state.arrived(version("a")), "nothing failed before");
    show(&mut state, Some(shown.clone()));
    assert!(state.missed(version("b")));
    assert!(state.diff.is_none() && state.rows.is_empty());
    assert_eq!(state.selection_text(|_| true), "", "nothing to copy as the other's");
    assert!(state.arrived(version("b")), "its failure is over");
    assert!(show(&mut state, Some(shown)), "the same lines show anew");
    assert!(!state.has_failed());
}

#[test]
fn a_failed_read_can_be_tried_again_and_keeps_the_diff_it_was_to_renew() {
    let mut state = State::default();
    state.arrived(version("a"));
    show(&mut state, Some(diff(&[(LineKind::Added, "x")])));
    assert!(!state.wants_read());
    assert!(state.begin_load(Source::default()).is_some());
    state.load_not_queued();
    assert!(!state.missed(version("a")));
    assert_eq!(state.rows.len(), 2);
    assert!(state.wants_read());
    assert!(state.begin_load(Source::default()).is_some());
    assert!(!state.wants_read(), "it is tried already");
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
fn a_confirmed_discard_follows_its_hunk_and_never_takes_another() {
    let mut state = State::default();
    let asked = diff(&[(LineKind::Added, "mine")]);
    assert!(show(&mut state, Some(asked.clone())));

    let mut grown = asked.clone();
    let above = diff(&[(LineKind::Added, "new above")]);
    grown.hunks[0].new_start += 1;
    grown.hunks[0].lines[0].new_number = Some(2);
    grown.hunks.insert(0, above.hunks[0].clone());
    assert!(show(&mut state, Some(grown)));
    let (_, index) = state.begin_discard(&asked.hunks[0]).unwrap();
    assert_eq!(index, 1, "a hunk that only moved is the same one");
    state.end_hunk();

    assert!(show(&mut state, Some(above)));
    assert!(state.begin_discard(&asked.hunks[0]).is_none(), "the hunk is gone");
    assert!(state.begin_hunk().is_some(), "a refused discard leaves nothing busy");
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
fn copying_from_two_columns_reads_as_from_the_unified_view() {
    let lines = [
        (LineKind::Context, "a"),
        (LineKind::Removed, "b"),
        (LineKind::Removed, "c"),
        (LineKind::Added, "B"),
        (LineKind::Added, "C"),
    ];
    let mut state = State::default();
    show(&mut state, Some(diff(&lines)));
    let whole = state.selection_text(|_| true);
    state.relined(Columns::Two, 0);
    assert_eq!(state.rows.len(), 4, "the header, a, b beside B and c beside C");
    assert_eq!(state.selection_text(|_| true), whole);
    assert_eq!(state.selection_text(|row| row == 2), "−b\n+B\n");
    assert_eq!(
        state.selection_text(|row| row == 1),
        " a\n",
        "once, though both sides show it"
    );
}

#[test]
fn another_layout_keeps_the_line_at_the_top() {
    let lines = [
        (LineKind::Removed, "a"),
        (LineKind::Removed, "b"),
        (LineKind::Added, "A"),
        (LineKind::Added, "B"),
        (LineKind::Context, "c"),
    ];
    let mut state = State::default();
    show(&mut state, Some(diff(&lines)));
    assert_eq!(state.relined(Columns::Two, 4), Some(2), "B stands beside b");
    assert_eq!(
        state.relined(Columns::One, 2),
        Some(2),
        "b is the first line of its row"
    );
    assert_eq!(state.relined(Columns::Two, 0), Some(0));
    assert_eq!(state.relined(Columns::One, 9), None);
}

#[test]
fn each_side_of_a_row_shows_its_line_and_an_empty_one_none() {
    let mut state = State::default();
    let lines = [(LineKind::Removed, "a"), (LineKind::Context, "b")];
    show(&mut state, Some(diff(&lines)));
    assert_eq!(state.rooms().count(), 0);
    assert!(state.beside(1, Side::Old).is_none(), "the unified view has no sides");
    state.relined(Columns::Two, 0);
    let text = |row, side| state.beside(row, side).map(|(line, _)| line.text().into_owned());
    assert_eq!(text(1, Side::Old).as_deref(), Some("a"));
    assert_eq!(text(1, Side::New), None);
    assert_eq!(text(2, Side::Old), text(2, Side::New));
    assert_eq!(text(0, Side::Old), None);
    assert_eq!(state.rooms().map(|(row, _)| row).collect::<Vec<_>>(), [1, 2]);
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
fn a_version_names_the_file_only_where_it_had_another_name() {
    let now = Path::new("src/new.rs");
    let side = |path: &str, from: Option<&str>| {
        let file = ide_git::ChangedFile {
            path: path.into(),
            change: Change::Modified,
            from: from.map(PathBuf::from),
        };
        version_side(&hash(), &file, now)
    };
    let commit = tf("Commit {}", &["abcdef0"]);
    assert_eq!(side("src/new.rs", None), commit);
    assert_eq!(side("src/old.rs", None), format!("{commit} · src/old.rs"));
    assert_eq!(
        side("src/new.rs", Some("src/old.rs")),
        format!("{commit} · src/old.rs → src/new.rs"),
        "the commit that renamed it"
    );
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
