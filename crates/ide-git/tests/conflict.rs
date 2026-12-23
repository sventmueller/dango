//! The versions git keeps of a file with a conflict (E345): a merge both sides changed, a file both added and a file
//! one side deleted while the other changed it.

#![expect(
    clippy::unwrap_used,
    reason = "test helpers, which the allow-*-in-tests settings miss"
)]

#[expect(dead_code, reason = "each test file uses a different part of the helpers")]
mod common;

use common::{Scratch, write};
use ide_git::{CommitOptions, Conflict, Policy, Repository};

fn commit(repository: &Repository, path: &str, content: &str, message: &str) {
    write(repository.root(), path, content);
    repository.stage(&[path]).unwrap();
    repository.commit(message, CommitOptions::default()).unwrap();
}

fn remove(scratch: &Scratch, repository: &Repository, path: &str, message: &str) {
    scratch.raw(repository.root(), &["rm", "--quiet", path]);
    repository.commit(message, CommitOptions::default()).unwrap();
}

/// Merges `topic` into `main` and expects it to stop at conflicts.
fn merge(scratch: &Scratch, repository: &Repository) {
    scratch.raw(repository.root(), &["switch", "--quiet", "main"]);
    assert!(!scratch.try_raw(repository.root(), &["merge", "--no-edit", "topic"]));
}

#[test]
fn a_file_both_sides_changed_has_all_three_versions() {
    let scratch = Scratch::new("conflict-modified");
    let repo = scratch.repository("repo", &[("a.txt", "base\n"), ("calm.txt", "calm\n")]);
    scratch.raw(repo.root(), &["switch", "--quiet", "-c", "topic"]);
    commit(&repo, "a.txt", "theirs\n", "topic");
    scratch.raw(repo.root(), &["switch", "--quiet", "main"]);
    commit(&repo, "a.txt", "ours\n", "main");
    merge(&scratch, &repo);
    let stages = ide_git::conflict_stages(&repo, &repo.root().join("a.txt"))
        .unwrap()
        .unwrap();
    assert_eq!(stages.kind, Conflict::BothModified);
    assert_eq!(stages.base.as_deref(), Some(&b"base\n"[..]));
    assert_eq!(stages.ours.as_deref(), Some(&b"ours\n"[..]));
    assert_eq!(stages.theirs.as_deref(), Some(&b"theirs\n"[..]));
    assert_eq!(
        ide_git::conflict_stages(&repo, std::path::Path::new("calm.txt")).unwrap(),
        None
    );
}

#[test]
fn a_file_both_sides_added_has_no_base() {
    let scratch = Scratch::new("conflict-added");
    let repo = scratch.repository("repo", &[("keep.txt", "keep\n")]);
    scratch.raw(repo.root(), &["switch", "--quiet", "-c", "topic"]);
    commit(&repo, "new.txt", "theirs\n", "topic");
    scratch.raw(repo.root(), &["switch", "--quiet", "main"]);
    commit(&repo, "new.txt", "ours\n", "main");
    merge(&scratch, &repo);
    let stages = ide_git::conflict_stages(&repo, std::path::Path::new("new.txt"))
        .unwrap()
        .unwrap();
    assert_eq!(stages.kind, Conflict::BothAdded);
    assert_eq!(stages.base, None);
    assert_eq!(stages.ours.as_deref(), Some(&b"ours\n"[..]));
    assert_eq!(stages.theirs.as_deref(), Some(&b"theirs\n"[..]));
}

#[test]
fn a_file_one_side_deleted_lacks_that_side() {
    let scratch = Scratch::new("conflict-deleted");
    let repo = scratch.repository("repo", &[("a.txt", "base\n")]);
    scratch.raw(repo.root(), &["switch", "--quiet", "-c", "topic"]);
    commit(&repo, "a.txt", "theirs\n", "topic");
    scratch.raw(repo.root(), &["switch", "--quiet", "main"]);
    remove(&scratch, &repo, "a.txt", "main");
    merge(&scratch, &repo);
    let stages = ide_git::conflict_stages(&repo, std::path::Path::new("a.txt"))
        .unwrap()
        .unwrap();
    assert_eq!(stages.kind, Conflict::DeletedByUs);
    assert!(stages.kind.is_deletion());
    assert_eq!(stages.base.as_deref(), Some(&b"base\n"[..]));
    assert_eq!(stages.ours, None);
    assert_eq!(stages.theirs.as_deref(), Some(&b"theirs\n"[..]));
}

#[test]
fn an_untrusted_folder_reads_no_versions() {
    let scratch = Scratch::new("conflict-untrusted");
    let repo = scratch.repository("repo", &[("a.txt", "base\n")]);
    scratch.raw(repo.root(), &["switch", "--quiet", "-c", "topic"]);
    commit(&repo, "a.txt", "theirs\n", "topic");
    scratch.raw(repo.root(), &["switch", "--quiet", "main"]);
    commit(&repo, "a.txt", "ours\n", "main");
    merge(&scratch, &repo);
    let untrusted = scratch.git().discover(repo.root(), Policy::Untrusted).unwrap();
    assert_eq!(
        ide_git::conflict_stages(&untrusted, std::path::Path::new("a.txt")).unwrap(),
        None
    );
}

#[test]
fn staging_the_checked_content_settles_the_conflict_whatever_the_file_holds_by_now() {
    let scratch = Scratch::new("conflict-stage-content");
    let repo = scratch.repository("repo", &[("a.sh", "base\n")]);
    std::fs::set_permissions(
        repo.root().join("a.sh"),
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .unwrap();
    commit(&repo, "a.sh", "base\n", "executable");
    scratch.raw(repo.root(), &["switch", "--quiet", "-c", "topic"]);
    commit(&repo, "a.sh", "theirs\n", "topic");
    scratch.raw(repo.root(), &["switch", "--quiet", "main"]);
    commit(&repo, "a.sh", "ours\n", "main");
    merge(&scratch, &repo);
    write(repo.root(), "a.sh", "<<<<<<< changed by another program\n");
    ide_git::stage_content(&repo, &repo.root().join("a.sh"), b"resolved\n".to_vec()).unwrap();
    assert_eq!(scratch.raw(repo.root(), &["show", ":a.sh"]), "resolved\n");
    assert_eq!(scratch.raw(repo.root(), &["ls-files", "--unmerged"]), "");
    let staged = scratch.raw(repo.root(), &["ls-files", "--stage", "a.sh"]);
    assert!(staged.starts_with("100755 "), "{staged}");
    assert_eq!(
        ide_git::conflict_stages(&repo, std::path::Path::new("a.sh")).unwrap(),
        None
    );
}
