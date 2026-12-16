use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ide_agent_host::turn_review::{self, TurnReview};
use ide_git::{CheckpointThread, Checkpoints, CommitOptions, Git};
use ide_process::Supervisor;

use super::review_files;

/// A finished turn in a fresh repository that changes two places of `f.txt` and adds the empty `empty.txt`.
fn reviewed(name: &str) -> (ide_core::testing::Scratch, Checkpoints, TurnReview) {
    let scratch = ide_core::testing::scratch(name);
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
    let numbered: String = (1..=30).map(|i| format!("line {i}\n")).collect();
    std::fs::write(root.join("f.txt"), &numbered).unwrap();
    repo.stage_all().unwrap();
    repo.commit("first", CommitOptions::default()).unwrap();
    let root = repo.root().to_path_buf();

    let checkpoints = Checkpoints::open(&git, &root).unwrap();
    let thread = CheckpointThread::new("t").unwrap();
    let started = checkpoints.create(&thread, "prompt", &[]).unwrap().checkpoint;
    let edited = numbered
        .replace("line 2\n", "two\n")
        .replace("line 28\n", "twenty-eight\n");
    std::fs::write(root.join("f.txt"), edited).unwrap();
    std::fs::write(root.join("empty.txt"), "").unwrap();
    let finished = checkpoints.finish(&started).unwrap();
    let files = checkpoints.turn_diff(&finished).unwrap();
    let fits = checkpoints.rejectable(&finished, &files).unwrap();
    (scratch, checkpoints, TurnReview::new(finished, files, &fits))
}

#[test]
fn a_turns_files_become_review_files_with_an_entry_for_each_hunk_and_one_for_a_file_without_lines() {
    let (_scratch, _, review) = reviewed("ui-agent-turn-review-files");
    let viewed: BTreeSet<PathBuf> = [PathBuf::from("f.txt")].into();
    let files = review_files(&review, &viewed);
    assert_eq!(files.len(), 2);
    let changed = files.iter().find(|f| f.path() == Path::new("f.txt")).unwrap();
    assert_eq!(changed.hunks().len(), 2);
    assert!(changed.hunks().iter().all(|h| h.accepted() && !h.is_locked()));
    let empty = files.iter().find(|f| f.path() == Path::new("empty.txt")).unwrap();
    assert_eq!(
        empty.hunks().len(),
        1,
        "a new file without lines is one part of its own"
    );
    let ids: BTreeSet<&str> = files.iter().flat_map(|f| f.hunks()).map(|h| h.id()).collect();
    assert_eq!(ids.len(), 3, "every part has a name of its own");
}

#[test]
fn a_part_taken_back_shows_unticked_and_locked_until_its_undo() {
    let (_scratch, checkpoints, mut review) = reviewed("ui-agent-turn-review-taken");
    let f = review
        .files()
        .iter()
        .position(|d| d.path() == Path::new("f.txt"))
        .unwrap();
    let id = review.entries(f)[0].id.clone();
    assert!(review.toggle(&id, false));
    let unticked = review_files(&review, &BTreeSet::new());
    assert!(!unticked[f].hunks()[0].accepted() && !unticked[f].hunks()[0].is_locked());

    let outcome = turn_review::take_back(&checkpoints, review.checkpoint(), review.files(), review.marked());
    review.took_back(outcome);
    let taken = review_files(&review, &BTreeSet::new());
    assert!(!taken[f].hunks()[0].accepted() && taken[f].hunks()[0].is_locked());

    let sent = review.to_undo();
    let results = turn_review::bring_back(&checkpoints, &sent);
    review.undone(&sent, &results);
    let back = review_files(&review, &BTreeSet::new());
    assert!(back[f].hunks()[0].accepted() && !back[f].hunks()[0].is_locked());
}
