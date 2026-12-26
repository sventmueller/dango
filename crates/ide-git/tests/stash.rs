//! The stash: parking changes, listing and reading entries, applying them back, and the state an apply that meets
//! conflicts leaves until it is finished or abandoned (E87).

#![expect(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

#[expect(dead_code, reason = "each test file uses a different part of the helpers")]
mod common;

use std::path::{Path, PathBuf};

use common::{Scratch, read, write};
use ide_git::{Applied, Change, Error, LineKind, Repository, StashOptions, StatusOptions, Unstash};

fn changed(repository: &Repository) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = repository
        .status(StatusOptions::default())
        .unwrap()
        .entries
        .into_iter()
        .map(|e| e.path)
        .collect();
    paths.sort();
    paths
}

fn message(text: &str) -> StashOptions {
    StashOptions {
        message: text.into(),
        ..StashOptions::default()
    }
}

#[test]
fn stashing_parks_changes_lists_them_newest_first_and_says_when_there_was_nothing() {
    let scratch = Scratch::new("stash-list");
    let repository = scratch.repository("r", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    assert!(!repository.stashes().push(&StashOptions::default()).unwrap());
    assert!(repository.stashes().list().unwrap().is_empty());

    write(repository.root(), "a.txt", "a changed\n");
    assert!(repository.stashes().push(&message("first")).unwrap());
    write(repository.root(), "b.txt", "b changed\n");
    write(repository.root(), "new.txt", "new\n");
    let options = StashOptions {
        message: "second: with new".into(),
        untracked: true,
        staged_only: false,
    };
    assert!(repository.stashes().push(&options).unwrap());
    assert!(changed(&repository).is_empty(), "{:?}", changed(&repository));

    let stashes = repository.stashes().list().unwrap();
    let listed: Vec<(usize, &str)> = stashes.iter().map(|s| (s.index, s.message.as_str())).collect();
    assert_eq!(listed, [(0, "On main: second: with new"), (1, "On main: first")]);
    assert!(stashes.iter().all(|s| s.hash.as_str().len() >= 40 && s.time > 0));

    let files: Vec<(PathBuf, Change)> = repository
        .stashes()
        .changes(&stashes[0].hash)
        .unwrap()
        .into_iter()
        .map(|f| (f.path, f.change))
        .collect();
    assert_eq!(
        files,
        [
            (PathBuf::from("b.txt"), Change::Modified),
            (PathBuf::from("new.txt"), Change::Added)
        ]
    );
    let new = repository
        .stashes()
        .diff(&stashes[0].hash, Path::new("new.txt"))
        .unwrap()
        .unwrap();
    assert_eq!(new.change, Change::Added);
    assert_eq!(new.hunks[0].lines[0].kind, LineKind::Added);
    let b = repository
        .stashes()
        .diff(&stashes[0].hash, Path::new("b.txt"))
        .unwrap()
        .unwrap();
    assert_eq!(b.hunks[0].lines.len(), 2);
    assert!(
        repository
            .stashes()
            .diff(&stashes[0].hash, Path::new("a.txt"))
            .unwrap()
            .is_none()
    );
}

#[test]
fn only_what_is_staged_can_be_stashed() {
    let scratch = Scratch::new("stash-staged");
    let repository = scratch.repository("r", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    write(repository.root(), "a.txt", "a staged\n");
    write(repository.root(), "b.txt", "b not staged\n");
    repository.stage(&["a.txt"]).unwrap();
    let options = StashOptions {
        staged_only: true,
        ..StashOptions::default()
    };
    assert!(repository.stashes().push(&options).unwrap());
    assert_eq!(read(repository.root(), "a.txt"), "a\n");
    assert_eq!(read(repository.root(), "b.txt"), "b not staged\n");
    assert_eq!(changed(&repository), [PathBuf::from("b.txt")]);
}

#[test]
fn applying_keeps_the_entry_popping_removes_it() {
    let scratch = Scratch::new("stash-apply");
    let repository = scratch.repository("r", &[("a.txt", "a\n")]);
    write(repository.root(), "a.txt", "a changed\n");
    write(repository.root(), "new.txt", "new\n");
    let options = StashOptions {
        untracked: true,
        ..StashOptions::default()
    };
    repository.stashes().push(&options).unwrap();
    let stash = repository.stashes().list().unwrap().remove(0);
    assert_eq!(
        repository.stashes().apply(&stash, Unstash::Apply).unwrap(),
        Applied::Clean
    );
    assert_eq!(read(repository.root(), "a.txt"), "a changed\n");
    assert_eq!(read(repository.root(), "new.txt"), "new\n");
    assert_eq!(repository.stashes().list().unwrap().len(), 1);
    assert_eq!(repository.stashes().waiting().unwrap(), None);

    scratch.raw(repository.root(), &["checkout", "--quiet", "--", "a.txt"]);
    std::fs::remove_file(repository.root().join("new.txt")).unwrap();
    assert_eq!(
        repository.stashes().apply(&stash, Unstash::Pop).unwrap(),
        Applied::Clean
    );
    assert_eq!(read(repository.root(), "a.txt"), "a changed\n");
    assert!(repository.stashes().list().unwrap().is_empty());
}

#[test]
fn an_entry_that_moved_is_neither_applied_nor_dropped() {
    let scratch = Scratch::new("stash-moved");
    let repository = scratch.repository("r", &[("a.txt", "a\n")]);
    write(repository.root(), "a.txt", "one\n");
    repository.stashes().push(&message("one")).unwrap();
    let old = repository.stashes().list().unwrap().remove(0);
    write(repository.root(), "a.txt", "two\n");
    repository.stashes().push(&message("two")).unwrap();
    assert!(matches!(
        repository.stashes().apply(&old, Unstash::Apply),
        Err(Error::StashMoved)
    ));
    assert!(matches!(
        repository.destructive().drop_stash(&old),
        Err(Error::StashMoved)
    ));
    let now = repository.stashes().list().unwrap();
    repository.destructive().drop_stash(&now[1]).unwrap();
    let left: Vec<String> = repository
        .stashes()
        .list()
        .unwrap()
        .into_iter()
        .map(|s| s.message)
        .collect();
    assert_eq!(left, ["On main: two"]);
    repository.destructive().clear_stashes().unwrap();
    assert!(repository.stashes().list().unwrap().is_empty());
}

/// A repository whose stash changes line 2 of `a.txt` while HEAD changed it otherwise since; `b.txt` has a change of
/// its own that is not staged and `staged.txt` one that is, and `brought.txt` is untracked in the stash.
fn conflicting(scratch: &Scratch) -> Repository {
    let repository = scratch.repository("r", &[("a.txt", "1\n2\n3\n"), ("b.txt", "b\n"), ("staged.txt", "s\n")]);
    write(repository.root(), "a.txt", "1\nstashed\n3\n");
    write(repository.root(), "brought.txt", "brought\n");
    let options = StashOptions {
        message: "work".into(),
        untracked: true,
        staged_only: false,
    };
    repository.stashes().push(&options).unwrap();
    write(repository.root(), "a.txt", "1\ncommitted\n3\n");
    scratch.raw(repository.root(), &["commit", "--quiet", "-am", "other"]);
    write(repository.root(), "b.txt", "b local\n");
    write(repository.root(), "staged.txt", "s local\n");
    repository.stage(&["staged.txt"]).unwrap();
    repository
}

#[test]
fn a_conflict_on_apply_waits_and_abandoning_it_puts_back_the_state_before() {
    let scratch = Scratch::new("stash-conflict");
    let repository = conflicting(&scratch);
    let before = scratch.raw(repository.root(), &["status", "--porcelain=v1"]);
    let stash = repository.stashes().list().unwrap().remove(0);
    assert_eq!(
        repository.stashes().apply(&stash, Unstash::Apply).unwrap(),
        Applied::Conflicts(vec![PathBuf::from("a.txt")])
    );
    assert!(read(repository.root(), "a.txt").contains("<<<<<<<"));
    assert!(repository.root().join("brought.txt").exists());
    let waiting = repository.stashes().waiting().unwrap().expect("the apply waits");
    assert_eq!((waiting.stash.as_str(), waiting.pop), (stash.hash.as_str(), false));
    assert_eq!(repository.operation().unwrap(), None);

    repository.destructive().abort_stash_apply().unwrap();
    assert_eq!(repository.stashes().waiting().unwrap(), None);
    assert_eq!(read(repository.root(), "a.txt"), "1\ncommitted\n3\n");
    assert_eq!(read(repository.root(), "b.txt"), "b local\n");
    assert_eq!(read(repository.root(), "staged.txt"), "s local\n");
    assert!(!repository.root().join("brought.txt").exists());
    assert_eq!(scratch.raw(repository.root(), &["status", "--porcelain=v1"]), before);
    assert_eq!(repository.stashes().list().unwrap().len(), 1);
}

#[test]
fn a_pop_with_conflicts_keeps_its_entry_and_finishing_marks_the_conflicts_resolved() {
    let scratch = Scratch::new("stash-pop-conflict");
    let repository = conflicting(&scratch);
    let stash = repository.stashes().list().unwrap().remove(0);
    assert!(matches!(
        repository.stashes().apply(&stash, Unstash::Pop).unwrap(),
        Applied::Conflicts(_)
    ));
    assert_eq!(repository.stashes().list().unwrap(), std::slice::from_ref(&stash));
    assert!(repository.stashes().waiting().unwrap().is_some_and(|s| s.pop));

    write(repository.root(), "a.txt", "1\nboth\n3\n");
    repository.stashes().finish().unwrap();
    assert_eq!(repository.stashes().waiting().unwrap(), None);
    let unmerged = scratch.raw(repository.root(), &["diff", "--name-only", "--diff-filter=U"]);
    assert!(unmerged.is_empty(), "{unmerged}");
    assert_eq!(read(repository.root(), "a.txt"), "1\nboth\n3\n");
    assert_eq!(repository.stashes().list().unwrap().len(), 1);
}

#[test]
fn local_changes_in_the_way_leave_everything_as_it_was() {
    let scratch = Scratch::new("stash-in-the-way");
    let repository = scratch.repository("r", &[("a.txt", "a\n")]);
    write(repository.root(), "a.txt", "stashed\n");
    repository.stashes().push(&StashOptions::default()).unwrap();
    write(repository.root(), "a.txt", "local\n");
    let stash = repository.stashes().list().unwrap().remove(0);
    assert!(matches!(
        repository.stashes().apply(&stash, Unstash::Pop),
        Err(Error::LocalChanges { .. })
    ));
    assert_eq!(read(repository.root(), "a.txt"), "local\n");
    assert_eq!(repository.stashes().waiting().unwrap(), None);
    assert_eq!(repository.stashes().list().unwrap().len(), 1);
}

#[test]
fn a_file_where_an_untracked_one_belongs_refuses_the_apply_and_leaves_everything_as_it_was() {
    let scratch = Scratch::new("stash-own-file");
    let repository = scratch.repository("r", &[("a.txt", "a\n")]);
    let root = repository.root();
    write(root, "a.txt", "changed\n");
    write(root, "new/file.txt", "stashed\n");
    let options = StashOptions {
        message: "both".into(),
        untracked: true,
        staged_only: false,
    };
    assert!(repository.stashes().push(&options).unwrap());
    let stash = repository.stashes().list().unwrap().remove(0);
    let refused = |path: &str| match repository.stashes().apply(&stash, Unstash::Pop) {
        Err(Error::LocalChanges { paths, .. }) => assert_eq!(paths, [PathBuf::from("new/file.txt")]),
        other => panic!("{path}: {other:?}"),
    };
    for own in ["new/file.txt", "new"] {
        write(root, own, "the user's own\n");
        refused(own);
        assert_eq!(read(root, own), "the user's own\n");
        assert_eq!(read(root, "a.txt"), "a\n", "a refused apply changes no tracked file");
        assert_eq!(repository.stashes().waiting().unwrap(), None);
        std::fs::remove_file(root.join(own)).unwrap();
        let _ = std::fs::remove_dir(root.join("new"));
    }
    assert_eq!(
        repository.stashes().apply(&stash, Unstash::Pop).unwrap(),
        Applied::Clean
    );
    assert_eq!(read(root, "new/file.txt"), "stashed\n");
}

#[test]
fn a_file_the_user_already_had_under_a_stashed_name_survives_an_apply_that_would_conflict() {
    let scratch = Scratch::new("stash-abandon-own-file");
    let repository = conflicting(&scratch);
    write(repository.root(), "brought.txt", "the user's own\n");
    let stash = repository.stashes().list().unwrap().remove(0);
    assert!(matches!(
        repository.stashes().apply(&stash, Unstash::Apply),
        Err(Error::LocalChanges { .. })
    ));
    repository.destructive().abort_stash_apply().unwrap();
    assert_eq!(read(repository.root(), "brought.txt"), "the user's own\n");
    assert_eq!(read(repository.root(), "a.txt"), "1\ncommitted\n3\n");
    assert_eq!(read(repository.root(), "b.txt"), "b local\n");
}

#[test]
fn a_waiting_apply_is_forgotten_once_head_moves_on() {
    let scratch = Scratch::new("stash-stale");
    let repository = conflicting(&scratch);
    let stash = repository.stashes().list().unwrap().remove(0);
    repository.stashes().apply(&stash, Unstash::Apply).unwrap();
    write(repository.root(), "a.txt", "1\nresolved\n3\n");
    scratch.raw(repository.root(), &["add", "--all"]);
    scratch.raw(
        repository.root(),
        &["commit", "--quiet", "-m", "resolved in a terminal"],
    );
    assert_eq!(repository.stashes().waiting().unwrap(), None);
}

#[test]
fn a_named_pipe_in_place_of_the_waiting_apply_is_an_error_without_waiting() {
    for name in ["ide-stash-apply.json", "term-stash-apply.json"] {
        let scratch = Scratch::new("stash-fifo");
        let repository = scratch.repository("r", &[("a.txt", "a\n")]);
        ide_core::testing::named_pipe(&repository.git_dir().join(name));
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || sender.send(repository.stashes().waiting().is_err()));
        let refused = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the read waited for a writer to a named pipe");
        assert!(refused);
    }
}

#[test]
fn a_record_of_an_apply_that_does_not_parse_is_put_aside_and_not_deleted() {
    let scratch = Scratch::new("stash-damaged");
    let repository = scratch.repository("r", &[("a.txt", "a\n")]);
    let file = repository.git_dir().join("ide-stash-apply.json");
    std::fs::write(&file, "{\"stash\": \"1111").unwrap();
    assert_eq!(repository.stashes().waiting().unwrap(), None);
    assert!(!file.exists());
    let aside = repository.git_dir().join("ide-stash-apply.json.bad");
    assert_eq!(std::fs::read_to_string(aside).unwrap(), "{\"stash\": \"1111");
}

#[test]
fn an_apply_waiting_under_the_earlier_name_of_its_file_is_still_known_and_abandoned() {
    let scratch = Scratch::new("stash-earlier");
    let repository = conflicting(&scratch);
    let stash = repository.stashes().list().unwrap().remove(0);
    repository.stashes().apply(&stash, Unstash::Apply).unwrap();
    let state = repository.stashes().waiting().unwrap().expect("the apply waits");
    let earlier = repository.git_dir().join("term-stash-apply.json");
    std::fs::rename(repository.git_dir().join("ide-stash-apply.json"), &earlier).unwrap();
    assert_eq!(repository.stashes().waiting().unwrap(), Some(state));
    repository.destructive().abort_stash_apply().unwrap();
    assert_eq!(repository.stashes().waiting().unwrap(), None);
    assert!(!earlier.exists());
}
