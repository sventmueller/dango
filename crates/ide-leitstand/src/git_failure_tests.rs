//! A git that fails says so (E508): each read an order's checks rest on answers with an error on a repository it cannot
//! read, never with what an order that changed nothing would get.

use super::*;

const UNKNOWN: &str = "1234567890123456789012345678901234567890";

/// Makes the index of the worktree at `path` unreadable, which stops git's status and diffs there.
fn break_index(repos: &Repos, path: &Path) {
    let copy = open_in(repos, path).unwrap();
    std::fs::write(copy.git_dir().join("index"), "no index").unwrap();
}

/// Makes the refs of the repository at `root` unreadable.
fn break_refs(root: &Path) {
    std::fs::write(root.join(".git/packed-refs"), "no refs\n").unwrap();
}

#[test]
fn a_diff_git_cannot_make_is_no_empty_change_list() {
    let (_scratch, _root, repos) = repository("failed-diff");
    let head = repos.head().unwrap().unwrap().to_string();
    assert_eq!(diff_names(&repos, &head, &head).unwrap(), []);
    assert!(diff_names(&repos, UNKNOWN, &head).is_err());
}

#[test]
fn a_reviewer_gets_no_empty_diff_when_git_fails() {
    let (_scratch, _root, repos) = repository("failed-review");
    let head = repos.head().unwrap().unwrap().to_string();
    assert!(review_input(&repos, &head, &head).is_ok());
    assert!(review_input(&repos, UNKNOWN, &head).is_err());
    assert!(same_diff(&repos, (UNKNOWN, &head), (&head, &head)).is_err());
}

#[test]
fn a_scan_that_cannot_read_the_changes_is_neither_clean_nor_without_gitleaks() {
    let (_scratch, root, repos) = repository("failed-scan");
    let rules = ide_git::FrozenRules::default();
    let tree = make_worktree(&repos, &root, &OrderId("o-1".into()), "order/o-1", &tip(&repos), "main").unwrap();
    assert!(scan(&repos, &tree.path, UNKNOWN, &rules).is_err());
    assert!(scan(&repos, &root.join("gone"), "HEAD", &rules).is_err());
    break_index(&repos, &tree.path);
    assert!(scan(&repos, &tree.path, "HEAD", &rules).is_err());
}

#[test]
fn refs_git_cannot_list_are_no_unchanged_refs() {
    let (_scratch, root, repos) = repository("failed-refs");
    let before = refs(&repos).unwrap();
    assert_eq!(ref_changes(&before, &refs(&repos).unwrap(), "order/o-1"), []);
    break_refs(&root);
    assert!(refs(&repos).is_err());
}

#[test]
fn a_gate_whose_leftovers_git_cannot_list_is_not_judged() {
    let (_scratch, root, repos) = repository("failed-status");
    assert!(crate::gates::left_behind(&repos).is_ok_and(|left| left.is_empty()));
    break_index(&repos, &root);
    assert!(crate::gates::left_behind(&repos).is_err());
}

#[test]
fn a_dependency_git_cannot_read_leaves_the_manifest_without_an_answer() {
    let (_scratch, root, repos) = repository("failed-manifest");
    let app = root.parent().unwrap().join("app");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(app.join("Cargo.toml"), "[dependencies]\nx = { path = \"../repo\" }\n").unwrap();
    assert!(crate::manifest::read(&app, &[], &repos.git).is_ok());
    break_index(&repos, &root);
    assert!(crate::manifest::read(&app, &[], &repos.git).is_err());
}

#[test]
fn a_worktree_that_is_gone_fails_the_merge_of_its_base() {
    let (_scratch, root, repos) = repository("failed-merge");
    let tree = make_worktree(&repos, &root, &OrderId("o-1".into()), "order/o-1", &tip(&repos), "main").unwrap();
    std::fs::remove_dir_all(&tree.path).unwrap();
    assert!(matches!(merge_target(&repos, &tree), OpResult::Failed { .. }));
}
