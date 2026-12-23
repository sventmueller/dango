use std::path::{Path, PathBuf};

use ide_git::{CheckpointThread, CommitOptions, Git};
use ide_process::Supervisor;

use super::*;

/// git without the user's or the system's configuration, and a repository in `scratch` holding `files`, committed.
fn repository(scratch: &Path, files: &[(&str, &str)]) -> (Git, PathBuf) {
    let home = scratch.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let git = Git::new(
        &Supervisor::new(),
        vec![
            ("PATH".into(), "/usr/bin:/bin:/usr/sbin:/sbin".into()),
            ("HOME".into(), home.to_string_lossy().into_owned()),
            ("GIT_CONFIG_GLOBAL".into(), "/dev/null".into()),
            ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
        ],
    );
    let root = scratch.join("repo");
    std::fs::create_dir_all(&root).unwrap();
    let repo = git.init(&root, ide_git::Policy::Trusted).unwrap();
    let config = repo.git_dir().join("config");
    let mut text = std::fs::read_to_string(&config).unwrap();
    text.push_str("[user]\n\tname = Test\n\temail = test@example.invalid\n[commit]\n\tgpgsign = false\n");
    std::fs::write(&config, text).unwrap();
    for (path, content) in files {
        std::fs::write(root.join(path), content).unwrap();
    }
    repo.stage_all().unwrap();
    repo.commit("first", CommitOptions::default()).unwrap();
    (git, repo.root().to_path_buf())
}

fn numbered(n: usize) -> String {
    (1..=n).map(|i| format!("line {i}\n")).collect()
}

/// A finished turn that changes two places of `f.txt` and adds `new.txt`, with its review.
fn reviewed(name: &str) -> (Checkpoints, PathBuf, TurnReview, ide_core::testing::Scratch) {
    reviewed_with(name, |root| {
        let edited = numbered(30)
            .replace("line 2\n", "two\n")
            .replace("line 28\n", "twenty-eight\n");
        std::fs::write(root.join("f.txt"), edited).unwrap();
        std::fs::write(root.join("new.txt"), "new\n").unwrap();
    })
}

/// A finished turn of `f.txt`, thirty numbered lines, in which `turn` changes the files, with its review.
fn reviewed_with(
    name: &str,
    turn: impl FnOnce(&Path),
) -> (Checkpoints, PathBuf, TurnReview, ide_core::testing::Scratch) {
    let scratch = ide_core::testing::scratch(name);
    let (git, root) = repository(&scratch, &[("f.txt", &numbered(30))]);
    let checkpoints = Checkpoints::open(&git, &root).unwrap();
    let thread = CheckpointThread::new("t").unwrap();
    let started = checkpoints.create(&thread, "prompt", &[]).unwrap().checkpoint;
    turn(&root);
    let finished = checkpoints.finish(&started).unwrap();
    let files = checkpoints.turn_diff(&finished).unwrap();
    let fits = checkpoints.rejectable(&finished, &files).unwrap();
    let review = TurnReview::new(finished, files, &fits);
    (checkpoints, root, review, scratch)
}

fn index_of(review: &TurnReview, path: &str) -> usize {
    review.files().iter().position(|d| d.path() == Path::new(path)).unwrap()
}

fn take(review: &mut TurnReview, checkpoints: &Checkpoints) {
    let outcome = take_back(checkpoints, review.checkpoint(), review.files(), review.marked());
    review.took_back(outcome);
}

#[test]
fn each_hunk_of_a_changed_file_and_each_new_file_is_an_entry_of_its_own() {
    let (_, _, review, _scratch) = reviewed("turn-review-entries");
    let f = index_of(&review, "f.txt");
    let new = index_of(&review, "new.txt");
    let entries = review.entries(f);
    assert_eq!(entries.len(), 2);
    assert_ne!(entries[0].id, entries[1].id);
    assert!(entries.iter().all(|e| e.accepted && !e.locked && e.notes.is_empty()));
    assert_eq!(review.entries(new).len(), 1);
    assert!(review.entries(99).is_empty());
}

#[test]
fn marked_parts_are_taken_back_shown_as_such_and_brought_back_by_one_undo() {
    let (checkpoints, root, mut review, _scratch) = reviewed("turn-review-reject");
    let f = index_of(&review, "f.txt");
    let new = index_of(&review, "new.txt");
    let second = review.entries(f)[1].id.clone();
    let whole = review.entries(new)[0].id.clone();
    assert!(review.toggle(&second, false) && review.toggle(&whole, false));
    assert!(!review.toggle(&second, false), "a marked part is marked once");
    assert!(f < new, "git lists the files by name");
    assert_eq!(review.marked(), [(f, vec![1]), (new, vec![0])]);

    take(&mut review, &checkpoints);
    let text = std::fs::read_to_string(root.join("f.txt")).unwrap();
    assert_eq!(text, numbered(30).replace("line 2\n", "two\n"));
    assert!(!root.join("new.txt").exists());
    assert_eq!(review.state(f, 1), Some(PartState::Rejected));
    let rejected = &review.entries(f)[1];
    assert!(!rejected.accepted && rejected.locked && !rejected.notes.is_empty());
    assert!(!review.toggle(&second, true), "a part taken back stays until its undo");
    assert!(review.marked().is_empty() && review.can_undo());

    let undo = review.to_undo();
    assert_eq!(undo.len(), 2);
    let results = bring_back(&checkpoints, &undo);
    review.undone(&undo, &results);
    assert!(!review.can_undo());
    assert_eq!(review.state(f, 1), Some(PartState::Kept));
    assert_eq!(review.state(new, 0), Some(PartState::Kept));
    assert_eq!(std::fs::read_to_string(root.join("new.txt")).unwrap(), "new\n");
    assert_eq!(checkpoints.diff(review.checkpoint()).unwrap(), review.files());
}

#[test]
fn a_part_whose_file_changed_since_is_stuck_and_an_unsaved_buffer_is_named() {
    let (checkpoints, root, mut review, _scratch) = reviewed("turn-review-stuck");
    let f = index_of(&review, "f.txt");
    let first = review.entries(f)[0].id.clone();
    let mine = numbered(30)
        .replace("line 2\n", "mine\n")
        .replace("line 28\n", "twenty-eight\n");
    std::fs::write(root.join("f.txt"), &mine).unwrap();
    assert!(review.toggle(&first, false));
    assert_eq!(
        review.unsaved_among(&root, &[root.join("f.txt"), root.join("other.txt")]),
        [root.join("f.txt")]
    );
    assert!(review.unsaved_among(&root, &[root.join("other.txt")]).is_empty());
    let mut without = review.clone();
    without.keep_files(&root, &[root.join("f.txt")]);
    assert!(without.marked().is_empty(), "the unsaved file's parts stay");

    take(&mut review, &checkpoints);
    assert_eq!(
        review.state(f, 0),
        Some(PartState::Stuck),
        "a part that no longer fits stays"
    );
    assert!(!review.can_undo());
    assert_eq!(std::fs::read_to_string(root.join("f.txt")).unwrap(), mine);
    let stuck = &review.entries(f)[0];
    assert!(stuck.accepted && stuck.locked && !stuck.notes.is_empty());

    std::fs::write(
        root.join("f.txt"),
        numbered(30)
            .replace("line 2\n", "two\n")
            .replace("line 28\n", "twenty-eight\n"),
    )
    .unwrap();
    let fits = checkpoints.rejectable(review.checkpoint(), review.files()).unwrap();
    review.refit(&fits);
    assert_eq!(
        review.state(f, 0),
        Some(PartState::Kept),
        "it fits again once the file is back"
    );
}

#[test]
fn an_undo_that_no_longer_fits_keeps_its_rejection() {
    let (checkpoints, root, mut review, _scratch) = reviewed("turn-review-undo-refused");
    let f = index_of(&review, "f.txt");
    let first = review.entries(f)[0].id.clone();
    review.toggle(&first, false);
    take(&mut review, &checkpoints);
    std::fs::write(root.join("f.txt"), "rewritten\n").unwrap();
    let sent = review.to_undo();
    let results = bring_back(&checkpoints, &sent);
    assert!(results[0].is_err());
    review.undone(&sent, &results);
    assert!(review.can_undo(), "the rejection waits for another try");
    assert_eq!(review.state(f, 0), Some(PartState::Rejected));
    assert_eq!(std::fs::read_to_string(root.join("f.txt")).unwrap(), "rewritten\n");
}

#[test]
fn ids_name_a_file_and_a_part() {
    assert_eq!(parse_id(&part_id(3, 7)), Some((3, 7)));
    assert_eq!(parse_id("x"), None);
    assert_eq!(parse_id("1:y"), None);
}

#[test]
fn a_second_answer_for_the_same_undo_leaves_the_earlier_rejections_alone() {
    let (checkpoints, _, mut review, _scratch) = reviewed("turn-review-undo-twice");
    let f = index_of(&review, "f.txt");
    let new = index_of(&review, "new.txt");
    let first = review.entries(f)[0].id.clone();
    let whole = review.entries(new)[0].id.clone();
    review.toggle(&first, false);
    take(&mut review, &checkpoints);
    review.toggle(&whole, false);
    take(&mut review, &checkpoints);

    let sent = review.to_undo();
    let results = bring_back(&checkpoints, &sent);
    let again = bring_back(&checkpoints, &sent);
    review.undone(&sent, &results);
    review.undone(&sent, &again);
    assert_eq!(review.state(new, 0), Some(PartState::Kept));
    assert_eq!(review.state(f, 0), Some(PartState::Rejected), "the earlier batch stays");
    assert!(review.can_undo());
}

#[test]
fn a_failed_second_attempt_never_shows_a_part_taken_back_as_kept() {
    let (checkpoints, _, mut review, _scratch) = reviewed("turn-review-reject-twice");
    let f = index_of(&review, "f.txt");
    let first = review.entries(f)[0].id.clone();
    review.toggle(&first, false);
    let marked = review.marked();
    let outcome = take_back(&checkpoints, review.checkpoint(), review.files(), marked.clone());
    let again = take_back(&checkpoints, review.checkpoint(), review.files(), marked);
    assert!(again.iter().all(|(_, _, r)| r.is_err()));
    review.took_back(outcome);
    review.took_back(again);
    assert_eq!(review.state(f, 0), Some(PartState::Rejected));
}

#[test]
fn an_excerpt_follows_the_rejected_hunks_above_and_none_is_offered_for_a_part_taken_back() {
    let (checkpoints, _, mut review, _scratch) = reviewed_with("turn-review-excerpt", |root| {
        let edited = numbered(30)
            .replace("line 2\n", "a\nb\nc\n")
            .replace("line 28\n", "twenty-eight\n");
        std::fs::write(root.join("f.txt"), edited).unwrap();
    });
    let f = index_of(&review, "f.txt");
    let hunk = &review.files()[f].hunks[1];
    let (start, end) = (hunk.new_start as usize, (hunk.new_start + hunk.new_count) as usize);
    assert_eq!(review.excerpt_lines(f, 1), Some(start..end));
    let first = review.entries(f)[0].id.clone();
    review.toggle(&first, false);
    take(&mut review, &checkpoints);
    assert_eq!(review.excerpt_lines(f, 0), None, "taken back");
    assert_eq!(
        review.excerpt_lines(f, 1),
        Some(start - 2..end - 2),
        "two lines fewer above"
    );
}

#[test]
fn an_unsaved_file_is_found_through_a_link_to_its_folder() {
    let (_, root, mut review, _scratch) = reviewed("turn-review-linked");
    let f = index_of(&review, "f.txt");
    let first = review.entries(f)[0].id.clone();
    review.toggle(&first, false);
    let link = root.with_file_name("linked");
    std::os::unix::fs::symlink(&root, &link).unwrap();
    let real = root.canonicalize().unwrap();
    let unsaved = [link.join("f.txt")];
    assert_eq!(review.unsaved_among(&real, &unsaved), unsaved);
    review.keep_files(&real, &unsaved);
    assert!(review.marked().is_empty());
}
