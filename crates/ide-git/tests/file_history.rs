//! The history of one file against real repositories: across renames and merges, page by page, and on a branch that is
//! not checked out; and the history of every branch.

#![expect(
    clippy::unwrap_used,
    reason = "test helpers, which the allow-*-in-tests settings miss"
)]

#[expect(dead_code, reason = "each test file uses a different part of the helpers")]
mod common;

use std::path::Path;

use common::{Scratch, numbered, write};
use ide_git::{Change, FileCommit, LineKind, Repository};

fn commit(scratch: &Scratch, repository: &Repository, message: &str) {
    scratch.raw(repository.root(), &["add", "--all"]);
    scratch.raw(repository.root(), &["commit", "--quiet", "-m", message]);
}

fn subjects(commits: &[FileCommit]) -> Vec<&str> {
    commits.iter().map(|c| c.commit.subject.as_str()).collect()
}

#[test]
fn a_history_goes_on_past_renames_deletions_and_other_files_commits() {
    let scratch = Scratch::new("file-history");
    let repository = scratch.repository("r", &[("src/old name.rs", &numbered(30)), ("b.txt", "b\n")]);
    let root = repository.root();
    write(root, "b.txt", "other\n");
    commit(&scratch, &repository, "beside it");
    scratch.raw(root, &["mv", "src/old name.rs", "new.rs"]);
    write(root, "new.rs", &format!("{}tail\n", numbered(30)));
    commit(&scratch, &repository, "rename");
    scratch.raw(root, &["rm", "--quiet", "new.rs"]);
    commit(&scratch, &repository, "gone");
    write(root, "new.rs", "again\n");
    commit(&scratch, &repository, "back");

    let history = repository.file_history(&root.join("new.rs"), 10, None).unwrap();
    assert_eq!(subjects(&history.commits), ["back", "gone", "rename", "first"]);
    assert!(!history.more && history.commits.iter().all(|c| c.in_head));
    let rename = &history.commits[2];
    assert!(matches!(rename.file.change, Change::Renamed { .. }));
    assert_eq!(rename.file.from.as_deref(), Some(Path::new("src/old name.rs")));
    assert_eq!(history.commits[3].file.path, Path::new("src/old name.rs"));

    let diff = |at: usize| {
        let entry = &history.commits[at];
        repository
            .one_commit(&entry.commit.hash)
            .diff_of(&entry.file)
            .unwrap()
            .unwrap()
    };
    let renamed = diff(2);
    assert!(matches!(renamed.change, Change::Renamed { .. }));
    let changed: Vec<String> = renamed
        .hunks
        .iter()
        .flat_map(|h| &h.lines)
        .filter(|l| l.kind != LineKind::Context)
        .map(|l| l.text().into_owned())
        .collect();
    assert_eq!(changed, ["tail"], "a rename shows what changed beside the name");
    assert_eq!(diff(1).change, Change::Deleted);
    assert_eq!((diff(0).change, diff(3).change), (Change::Added, Change::Added));

    let page = repository.file_history(Path::new("new.rs"), 2, None).unwrap();
    assert_eq!((subjects(&page.commits), page.more), (vec!["back", "gone"], true));
    let nothing = repository.file_history(Path::new("never.rs"), 2, None).unwrap();
    assert!(nothing.commits.is_empty() && !nothing.more);
}

#[test]
fn a_rename_not_committed_yet_names_the_file_head_knows() {
    let scratch = Scratch::new("file-history-staged");
    let repository = scratch.repository("r", &[("old.rs", &numbered(30)), ("b.txt", "b\n")]);
    let root = repository.root();
    let renamed = |name: &str| {
        let found = repository.uncommitted_rename(&root.join(name)).unwrap();
        found.map(|file| (file.path, file.from))
    };
    assert_eq!(renamed("old.rs"), None);
    std::fs::create_dir(root.join("src")).unwrap();
    scratch.raw(root, &["mv", "old.rs", "src/new.rs"]);
    write(root, "added.rs", "added\n");
    write(root, "loose.rs", "loose\n");
    scratch.raw(root, &["add", "added.rs"]);
    assert_eq!(
        renamed("src/new.rs"),
        Some(("src/new.rs".into(), Some("old.rs".into())))
    );
    for name in ["b.txt", "old.rs", "added.rs", "loose.rs"] {
        assert_eq!(renamed(name), None, "{name}");
    }
    scratch.raw(root, &["commit", "--quiet", "-m", "rename"]);
    assert_eq!(renamed("src/new.rs"), None, "git follows it from here on");
    let empty = scratch.repository("empty", &[]);
    assert_eq!(empty.uncommitted_rename(Path::new("a.txt")).unwrap(), None);
}

#[test]
fn a_name_that_begins_with_a_control_character_keeps_its_history() {
    let scratch = Scratch::new("file-history-names");
    let repository = scratch.repository("r", &[("\nold.txt", &numbered(30))]);
    let root = repository.root();
    scratch.raw(root, &["mv", "\nold.txt", "\u{1e}new.txt"]);
    commit(&scratch, &repository, "rename");
    let history = repository.file_history(&root.join("\u{1e}new.txt"), 10, None).unwrap();
    assert_eq!(subjects(&history.commits), ["rename", "first"]);
    assert_eq!(history.commits[1].file.path, Path::new("\nold.txt"));
    let first = &history.commits[1];
    let diff = repository.one_commit(&first.commit.hash).diff_of(&first.file).unwrap();
    assert_eq!(diff.unwrap().change, Change::Added);
}

#[test]
fn a_merge_shows_only_where_it_differs_from_both_parents() {
    let scratch = Scratch::new("file-history-merge");
    let repository = scratch.repository("r", &[("a.txt", "1\n"), ("b.txt", "b\n")]);
    let root = repository.root();
    scratch.raw(root, &["switch", "--quiet", "-c", "topic"]);
    write(root, "a.txt", "topic\n");
    commit(&scratch, &repository, "topic");
    scratch.raw(root, &["switch", "--quiet", "main"]);
    write(root, "a.txt", "main\n");
    commit(&scratch, &repository, "main");
    assert!(!scratch.try_raw(root, &["merge", "--quiet", "topic"]));
    write(root, "a.txt", "both\n");
    commit(&scratch, &repository, "resolved");
    scratch.raw(root, &["switch", "--quiet", "-c", "beside"]);
    write(root, "b.txt", "beside\n");
    commit(&scratch, &repository, "beside");
    scratch.raw(root, &["switch", "--quiet", "main"]);
    scratch.raw(root, &["merge", "--quiet", "--no-ff", "-m", "clean", "beside"]);

    let history = repository.file_history(Path::new("a.txt"), 10, None).unwrap();
    let mut listed = subjects(&history.commits);
    assert_eq!(listed.remove(0), "resolved");
    listed.sort_unstable();
    assert_eq!(listed, ["first", "main", "topic"]);
    let merge = &history.commits[0];
    assert_eq!((merge.commit.parents.len(), merge.file.change), (2, Change::Modified));
    let diff = repository.one_commit(&merge.commit.hash).diff_of(&merge.file).unwrap();
    assert_eq!(diff.unwrap().hunks.len(), 1, "against its first parent");
    let beside = repository.file_history(Path::new("b.txt"), 10, None).unwrap();
    assert_eq!(subjects(&beside.commits), ["beside", "first"]);
}

#[test]
fn a_commit_of_another_branch_starts_the_history_there() {
    let scratch = Scratch::new("file-history-branch");
    let repository = scratch.repository("r", &[("a.txt", "1\n")]);
    let root = repository.root();
    scratch.raw(root, &["switch", "--quiet", "-c", "topic"]);
    write(root, "a.txt", "topic\n");
    commit(&scratch, &repository, "topic");
    let topic = repository.head().unwrap().unwrap();
    scratch.raw(root, &["switch", "--quiet", "main"]);
    write(root, "a.txt", "main\n");
    commit(&scratch, &repository, "main");
    let main = repository.head().unwrap().unwrap();

    let there = repository.file_history(Path::new("a.txt"), 10, Some(&topic)).unwrap();
    let listed: Vec<_> = there
        .commits
        .iter()
        .map(|c| (c.commit.subject.as_str(), c.in_head))
        .collect();
    assert_eq!(listed, [("topic", false), ("first", true)]);
    let here = repository.file_history(Path::new("a.txt"), 10, Some(&main)).unwrap();
    assert_eq!(subjects(&here.commits), ["main", "first"]);
}

#[test]
fn every_branch_shows_in_the_history_of_all_of_them() {
    let scratch = Scratch::new("history-branches");
    let repository = scratch.repository("r", &[("a.txt", "1\n")]);
    let root = repository.root();
    scratch.raw(root, &["switch", "--quiet", "-c", "topic"]);
    write(root, "a.txt", "topic\n");
    commit(&scratch, &repository, "topic");
    scratch.raw(root, &["update-ref", "refs/remotes/origin/far", "topic"]);
    write(root, "a.txt", "far\n");
    commit(&scratch, &repository, "far");
    scratch.raw(root, &["update-ref", "refs/remotes/origin/far", "HEAD"]);
    scratch.raw(root, &["reset", "--quiet", "--hard", "HEAD~1"]);
    scratch.raw(root, &["switch", "--quiet", "main"]);
    let names = |commits: Vec<ide_git::Commit>| commits.into_iter().map(|c| c.subject).collect::<Vec<_>>();
    assert_eq!(names(repository.history(10, None).unwrap()), ["first"]);
    assert_eq!(
        names(repository.history_of_branches(10).unwrap()),
        ["far", "topic", "first"]
    );
    assert_eq!(names(repository.history_of_branches(2).unwrap()), ["far", "topic"]);
    let empty = scratch.repository("empty", &[]);
    assert!(empty.history_of_branches(10).unwrap().is_empty());
    let nothing = empty.file_history(Path::new("a.txt"), 10, None).unwrap();
    assert!(nothing.commits.is_empty());
}
