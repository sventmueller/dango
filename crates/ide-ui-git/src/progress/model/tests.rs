use std::path::PathBuf;
use std::time::{Duration, Instant};

use ide_git::{EntryKind, FileState, Operation, StatusEntry};

use super::*;
use crate::model::{Busy, FileRow, Mark, State, Task};

fn on(head: Option<&str>) -> State {
    let mut state = State::default();
    state.branch.head = head.map(str::to_string);
    state
}

fn conflict() -> FileRow {
    FileRow {
        entry: StatusEntry {
            path: PathBuf::from("clash.rs"),
            kind: EntryKind::Ordinary,
            index: FileState::Unmerged,
            worktree: FileState::Unmerged,
            submodule: None,
        },
        mark: Mark::Conflict,
    }
}

#[test]
fn progress_shows_at_first_on_a_new_phase_and_otherwise_at_most_every_interval() {
    let mut throttle = Throttle::default();
    let start = Instant::now();
    assert!(throttle.due("Receiving", start));
    assert!(!throttle.due("Receiving", start + Duration::from_millis(50)));
    assert!(throttle.due("Resolving", start + Duration::from_millis(60)));
    assert!(!throttle.due("Resolving", start + Duration::from_millis(159)));
    assert!(throttle.due("Resolving", start + Duration::from_millis(160)));
}

#[test]
fn the_popup_lists_local_branches_then_remote_ones_without_a_local_namesake() {
    let branches = [
        ("main", false),
        ("feature", false),
        ("origin/HEAD", true),
        ("origin/main", true),
        ("origin/other", true),
        ("upstream/feature", true),
    ];
    let menu = branch_menu(branches, Some("main"));
    assert_eq!(menu.locals, ["main", "feature"]);
    assert_eq!(menu.remotes, ["origin/other"]);
}

#[test]
fn a_head_git_did_not_list_comes_first() {
    let menu = branch_menu([("main", false)], Some("unborn"));
    assert_eq!(menu.locals, ["unborn", "main"]);
    assert!(menu.remotes.is_empty());
    let detached = branch_menu([("main", false)], None);
    assert_eq!(detached.locals, ["main"]);
}

#[test]
fn the_distance_shows_only_while_the_branch_is_ahead_or_behind() {
    assert_eq!(distance(None), None);
    assert_eq!(distance(Some((0, 0))), None);
    assert_eq!(distance(Some((2, 0))).as_deref(), Some("↑2 ↓0"));
    assert_eq!(distance(Some((0, 5))).as_deref(), Some("↑0 ↓5"));
}

#[test]
fn progress_names_its_share_when_git_gives_one() {
    assert_eq!(progress_text("Receiving objects", Some(42)), "Receiving objects 42 %");
    assert_eq!(progress_text("Counting", None), "Counting");
}

#[test]
fn an_idle_panel_on_a_branch_offers_everything() {
    let enabled = enabled(&on(Some("main")));
    assert_eq!(
        enabled,
        Enabled {
            fetch: true,
            commit: true,
            resume: true,
            abort: true,
            remote: true,
            branch: true
        }
    );
}

#[test]
fn nothing_starts_while_something_runs() {
    let mut state = on(Some("main"));
    state.busy = Some(Busy {
        task: Task::Fetch,
        cancel: None,
    });
    let enabled = enabled(&state);
    assert!(!enabled.fetch && !enabled.commit && !enabled.resume && !enabled.abort);
    assert!(!enabled.remote && !enabled.branch);
}

#[test]
fn a_detached_head_neither_pulls_nor_pushes() {
    let enabled = enabled(&on(None));
    assert!(!enabled.remote);
    assert!(enabled.fetch && enabled.commit);
}

#[test]
fn a_stepping_operation_blocks_commits_but_a_merge_does_not() {
    for (operation, commit) in [
        (Operation::Merge, true),
        (Operation::Rebase, false),
        (Operation::CherryPick, false),
        (Operation::Revert, false),
    ] {
        let mut state = on(Some("main"));
        state.operation = Some(operation);
        assert_eq!(enabled(&state).commit, commit, "{operation:?}");
    }
}

#[test]
fn resuming_waits_for_the_last_conflict() {
    let mut state = on(Some("main"));
    state.operation = Some(Operation::Merge);
    state.model.conflicts = vec![conflict()];
    assert!(!enabled(&state).resume);
    state.model.conflicts.clear();
    assert!(enabled(&state).resume);
}
