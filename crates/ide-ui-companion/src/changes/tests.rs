use ide_git::{CheckpointThread, Checkpoints};

use super::*;
use crate::testing::{git, repository};

/// The checkpoints of the repository `work`, as an agent tab of its folder keeps them.
fn store_of(work: &std::path::Path) -> Checkpoints {
    crate::testing::install();
    let git = ide_ui_git::git().unwrap();
    Checkpoints::open(&git, work).unwrap()
}

#[test]
fn a_threads_checkpoints_list_the_files_changed_since_each() {
    let work = repository("changes-list");
    let store = store_of(&work);
    let thread = CheckpointThread::new("t1").unwrap();
    let first = store.create(&thread, "Fix the bug", &[]).unwrap().checkpoint;
    std::fs::write(work.join("a.txt"), "one\ntwo\n").unwrap();
    let at = At::of_folder(work.clone(), true);
    let changes = changes_of(&store, std::slice::from_ref(&first), &at).unwrap();
    assert_eq!(changes.head, git(&work, &["rev-parse", "HEAD"]));
    assert_eq!(changes.reason, None);
    assert_eq!(changes.checkpoints.len(), 1);
    let listed = &changes.checkpoints[0];
    assert_eq!((listed.id.as_str(), listed.title.as_str()), ("1", "Fix the bug"));
    assert_eq!(listed.files.len(), 1);
    assert_eq!(
        (listed.files[0].path.as_str(), listed.files[0].added),
        ("a.txt", Some(1))
    );
    let none = changes_of(&store, &[], &at).unwrap();
    assert!(none.checkpoints.is_empty() && none.reason.is_some());
}

#[test]
fn a_checkpoints_diff_shows_one_files_lines_and_none_for_an_unchanged_file() {
    let work = repository("changes-diff");
    let store = store_of(&work);
    let thread = CheckpointThread::new("t1").unwrap();
    let first = store.create(&thread, "Before", &[]).unwrap().checkpoint;
    std::fs::write(work.join("a.txt"), "one\ntwo\n").unwrap();
    let changed = diff_since(&store, &first, "a.txt").unwrap();
    assert_eq!(changed.reason, None);
    assert!(
        changed
            .lines
            .iter()
            .any(|line| line.kind == ide_companion::DiffKind::Added && line.text == "two")
    );
    let unchanged = diff_since(&store, &first, "b.txt").unwrap();
    assert!(unchanged.lines.is_empty() && unchanged.reason.is_some());
}

#[test]
fn a_thread_this_mac_no_longer_has_is_refused() {
    let stage = crate::testing::stage(Vec::new());
    let (cx, _) = stage.linked("mac");
    let gone = ide_companion::Forwarded::refused(gone());
    let (sent, got) = crate::testing::answer();
    changes(&cx, "mac", "mac-1-2", sent);
    assert_eq!(got.try_recv().ok(), Some(gone.clone()));
    let (sent, got) = crate::testing::answer();
    diff(&cx, "mac", "mac-1-2", "1", "a.txt", sent);
    assert_eq!(got.try_recv().ok(), Some(gone.clone()));
    let (sent, got) = crate::testing::answer();
    restore(&cx, "mac", "mac-1-2", "1", "head", sent);
    assert_eq!(got.try_recv().ok(), Some(gone));
}
