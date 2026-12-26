//! Taking back parts of a finished turn (E356): hunks and whole files, refused when they no longer fit, brought back
//! by their undo, and never touching the index.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test helpers, which the allow-*-in-tests settings miss"
)]

#[expect(dead_code, reason = "each test file uses a different part of the helpers")]
mod common;

use std::path::Path;

use common::{Scratch, numbered, read, write};
use ide_git::{Checkpoint, CheckpointThread, Checkpoints, Error, FileDiff, parts_of};

fn thread() -> CheckpointThread {
    CheckpointThread::new("t").unwrap()
}

fn file<'a>(diffs: &'a [FileDiff], path: &str) -> &'a FileDiff {
    diffs
        .iter()
        .find(|d| d.path() == Path::new(path))
        .unwrap_or_else(|| panic!("{path} not in {diffs:?}"))
}

/// A turn that changes two places of `f.txt`, adds `new.txt` and deletes `gone.txt`, finished.
fn turn(checkpoints: &Checkpoints, root: &Path) -> Checkpoint {
    let checkpoint = checkpoints.create(&thread(), "prompt", &[]).unwrap().checkpoint;
    let edited = numbered(30)
        .replace("line 2\n", "two\n")
        .replace("line 28\n", "twenty-eight\n");
    write(root, "f.txt", &edited);
    write(root, "new.txt", "new\n");
    std::fs::remove_file(root.join("gone.txt")).unwrap();
    checkpoints.finish(&checkpoint).unwrap()
}

fn staged(scratch: &Scratch, root: &Path) -> String {
    scratch.raw(root, &["diff", "--cached", "--name-status"])
}

#[test]
fn hunks_and_whole_files_are_taken_back_and_brought_back_without_touching_the_index() {
    let scratch = Scratch::new("turn-reject");
    let repository = scratch.repository(
        "r",
        &[("f.txt", &numbered(30)), ("gone.txt", "gone\n"), ("s.txt", "s\n")],
    );
    let root = repository.root();
    write(root, "s.txt", "staged\n");
    repository.stage(&["s.txt"]).unwrap();
    let index_before = staged(&scratch, root);
    let checkpoints = Checkpoints::for_repository(&repository);
    let checkpoint = turn(&checkpoints, root);
    let diffs = checkpoints.turn_diff(&checkpoint).unwrap();
    let f = file(&diffs, "f.txt");
    assert_eq!(parts_of(f), 2);
    assert_eq!(parts_of(file(&diffs, "new.txt")), 1, "a new file is one part");
    assert_eq!(parts_of(file(&diffs, "gone.txt")), 1, "a deleted file is one part");
    let all = checkpoints.rejectable(&checkpoint, &diffs).unwrap();
    assert!(all.iter().flatten().all(|ok| *ok), "{all:?}");

    let second = checkpoints.reject(&checkpoint, f, &[1]).unwrap();
    assert_eq!(read(root, "f.txt"), numbered(30).replace("line 2\n", "two\n"));
    let first = checkpoints.reject(&checkpoint, f, &[0]).unwrap();
    assert_eq!(read(root, "f.txt"), numbered(30));
    let added = checkpoints.reject(&checkpoint, file(&diffs, "new.txt"), &[0]).unwrap();
    assert!(!root.join("new.txt").exists());
    let deleted = checkpoints.reject(&checkpoint, file(&diffs, "gone.txt"), &[0]).unwrap();
    assert_eq!(read(root, "gone.txt"), "gone\n");
    assert_eq!(
        staged(&scratch, root),
        index_before,
        "the index stays as the user left it"
    );

    checkpoints.undo_rejection(&second).unwrap();
    assert_eq!(read(root, "f.txt"), numbered(30).replace("line 28\n", "twenty-eight\n"));
    checkpoints.undo_rejection(&first).unwrap();
    checkpoints.undo_rejection(&added).unwrap();
    checkpoints.undo_rejection(&deleted).unwrap();
    assert_eq!(
        checkpoints.diff(&checkpoint).unwrap(),
        diffs,
        "every undo brings the turn's state back"
    );
    assert!(!root.join("gone.txt").exists());
    assert_eq!(staged(&scratch, root), index_before);
}

#[test]
fn parts_changed_since_the_turn_are_not_rejectable_and_refused() {
    let scratch = Scratch::new("turn-reject-changed");
    let repository = scratch.repository("r", &[("f.txt", &numbered(30)), ("gone.txt", "gone\n")]);
    let root = repository.root();
    let checkpoints = Checkpoints::for_repository(&repository);
    let checkpoint = turn(&checkpoints, root);
    let diffs = checkpoints.turn_diff(&checkpoint).unwrap();

    let mine = numbered(30)
        .replace("line 2\n", "mine\n")
        .replace("line 28\n", "twenty-eight\n");
    write(root, "f.txt", &mine);
    write(root, "new.txt", "new, then mine\n");
    let rejectable = checkpoints.rejectable(&checkpoint, &diffs).unwrap();
    let at = |path: &str| {
        let index = diffs.iter().position(|d| d.path() == Path::new(path)).unwrap();
        rejectable[index].clone()
    };
    assert_eq!(
        at("f.txt"),
        [false, true],
        "only the hunk the user left alone still fits"
    );
    assert_eq!(at("new.txt"), [false]);
    assert_eq!(at("gone.txt"), [true]);

    let refused = checkpoints.reject(&checkpoint, file(&diffs, "f.txt"), &[0]);
    assert!(matches!(refused, Err(Error::PatchDoesNotApply { .. })), "{refused:?}");
    let refused = checkpoints.reject(&checkpoint, file(&diffs, "new.txt"), &[0]);
    assert!(matches!(refused, Err(Error::PatchDoesNotApply { .. })), "{refused:?}");
    assert_eq!(read(root, "f.txt"), mine, "a refusal changes nothing");
    assert_eq!(read(root, "new.txt"), "new, then mine\n");

    let kept = checkpoints.reject(&checkpoint, file(&diffs, "f.txt"), &[1]).unwrap();
    write(root, "f.txt", "rewritten\n");
    let undone = checkpoints.undo_rejection(&kept);
    assert!(matches!(undone, Err(Error::PatchDoesNotApply { .. })), "{undone:?}");
    assert_eq!(
        read(root, "f.txt"),
        "rewritten\n",
        "an undo never writes over a later change"
    );
}

#[test]
fn a_running_turn_has_nothing_to_take_back() {
    let scratch = Scratch::new("turn-reject-running");
    let repository = scratch.repository("r", &[("a.txt", "a\n")]);
    let root = repository.root();
    let checkpoints = Checkpoints::for_repository(&repository);
    let checkpoint = checkpoints.create(&thread(), "prompt", &[]).unwrap().checkpoint;
    write(root, "a.txt", "agent\n");
    let diffs = checkpoints.turn_diff(&checkpoint).unwrap();
    assert_eq!(checkpoints.rejectable(&checkpoint, &diffs).unwrap(), [vec![false]]);
    assert!(checkpoints.reject(&checkpoint, &diffs[0], &[0]).is_err());
    assert_eq!(read(root, "a.txt"), "agent\n");
}

#[test]
fn a_file_the_snapshot_leaves_out_is_never_written_over() {
    let scratch = Scratch::new("turn-reject-skipped");
    let repository = scratch.repository("r", &[("a.txt", "a\n")]);
    let root = repository.root();
    write(root, "notes.txt", "small\n");
    let checkpoints = Checkpoints::for_repository(&repository).with_max_file_size(64);
    let checkpoint = checkpoints.create(&thread(), "prompt", &[]).unwrap().checkpoint;
    std::fs::remove_file(root.join("notes.txt")).unwrap();
    let checkpoint = checkpoints.finish(&checkpoint).unwrap();
    let diffs = checkpoints.turn_diff(&checkpoint).unwrap();
    let large = "mine\n".repeat(100);
    write(root, "notes.txt", &large);

    let refused = checkpoints.reject(&checkpoint, file(&diffs, "notes.txt"), &[0]);
    assert!(matches!(refused, Err(Error::PatchDoesNotApply { .. })), "{refused:?}");
    assert_eq!(read(root, "notes.txt"), large, "a file too large to snapshot stays");
}

#[test]
fn a_rename_that_cannot_be_written_back_keeps_the_new_name() {
    use std::os::unix::fs::PermissionsExt;
    let scratch = Scratch::new("turn-reject-rollback");
    let repository = scratch.repository("r", &[("old/a.txt", &numbered(20))]);
    let root = repository.root();
    let checkpoints = Checkpoints::for_repository(&repository);
    let checkpoint = checkpoints.create(&thread(), "prompt", &[]).unwrap().checkpoint;
    std::fs::remove_dir_all(root.join("old")).unwrap();
    write(root, "b.txt", &numbered(20));
    let checkpoint = checkpoints.finish(&checkpoint).unwrap();
    let diffs = checkpoints.turn_diff(&checkpoint).unwrap();
    assert_eq!(diffs.len(), 1, "{diffs:?}");
    std::fs::create_dir(root.join("old")).unwrap();
    std::fs::set_permissions(root.join("old"), std::fs::Permissions::from_mode(0o555)).unwrap();

    let refused = checkpoints.reject(&checkpoint, &diffs[0], &[0]);
    std::fs::set_permissions(root.join("old"), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(refused.is_err(), "{refused:?}");
    assert_eq!(
        read(root, "b.txt"),
        numbered(20),
        "the new name stays when the old one cannot be written"
    );
}

#[test]
fn the_mode_change_goes_back_with_the_last_hunk_and_returns_with_its_undo() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |root: &Path| std::fs::metadata(root.join("f.txt")).unwrap().permissions().mode() & 0o111 != 0;
    let scratch = Scratch::new("turn-reject-mode");
    let repository = scratch.repository("r", &[("f.txt", &numbered(30))]);
    let root = repository.root();
    let checkpoints = Checkpoints::for_repository(&repository);
    let checkpoint = checkpoints.create(&thread(), "prompt", &[]).unwrap().checkpoint;
    let edited = numbered(30)
        .replace("line 2\n", "two\n")
        .replace("line 28\n", "twenty-eight\n");
    write(root, "f.txt", &edited);
    std::fs::set_permissions(root.join("f.txt"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let checkpoint = checkpoints.finish(&checkpoint).unwrap();
    let diffs = checkpoints.turn_diff(&checkpoint).unwrap();
    let f = file(&diffs, "f.txt");
    assert_eq!(parts_of(f), 2);

    let second = checkpoints.reject(&checkpoint, f, &[1]).unwrap();
    assert!(mode(root), "a hunk of the agent's is still there");
    let first = checkpoints.reject(&checkpoint, f, &[0]).unwrap();
    assert_eq!(read(root, "f.txt"), numbered(30));
    assert!(!mode(root), "the last hunk takes the mode back");

    checkpoints.undo_rejection(&first).unwrap();
    assert!(mode(root));
    checkpoints.undo_rejection(&second).unwrap();
    assert_eq!(checkpoints.diff(&checkpoint).unwrap(), diffs);
}

#[test]
fn a_file_that_was_ignored_before_the_turn_is_no_file_the_turn_added() {
    let scratch = Scratch::new("turn-unignored");
    let repository = scratch.repository("r", &[(".gitignore", ".env\n")]);
    let root = repository.root();
    write(root, ".env", "the user's secret\n");
    let checkpoints = Checkpoints::for_repository(&repository);
    let checkpoint = checkpoints.create(&thread(), "prompt", &[]).unwrap().checkpoint;
    write(root, ".gitignore", "target\n");
    let checkpoint = checkpoints.finish(&checkpoint).unwrap();
    let diffs = checkpoints.turn_diff(&checkpoint).unwrap();
    let env = file(&diffs, ".env");
    assert_eq!(
        checkpoints.rejectable(&checkpoint, std::slice::from_ref(env)).unwrap(),
        [[false]]
    );
    assert!(matches!(
        checkpoints.reject(&checkpoint, env, &[0]),
        Err(Error::PatchDoesNotApply { .. })
    ));
    assert_eq!(read(root, ".env"), "the user's secret\n");
}
