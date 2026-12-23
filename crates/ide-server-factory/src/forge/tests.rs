use std::path::Path;

use super::*;

/// Runs git with `args` in `dir`, without the user's configuration, and asserts it succeeded.
pub(crate) fn git(dir: &Path, args: &[&str]) {
    let done = std::process::Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&done.stderr)
    );
}

/// A repository in `dir` with one commit on `main`, whose `origin` at `url` names `trunk` its default branch.
pub(crate) fn repository(dir: &Path, url: &str) {
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["remote", "add", "origin", url]);
    git(dir, &["commit", "-q", "--allow-empty", "-m", "first"]);
    git(dir, &["update-ref", "refs/remotes/origin/trunk", "HEAD"]);
    git(
        dir,
        &["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/trunk"],
    );
}

fn discovered(dir: &Path) -> Repository {
    ide_git::Git::new(ide_process::Supervisor::global(), std::env::vars().collect())
        .discover(dir, ide_git::Policy::Trusted)
        .unwrap()
}

#[test]
fn the_remote_is_the_tracked_one_else_origin_else_the_first() {
    let scratch = ide_core::testing::Scratch::new("server-ci-remotes");
    let work = scratch.path();
    git(work, &["init", "-q", "-b", "main"]);
    git(work, &["commit", "-q", "--allow-empty", "-m", "first"]);
    let repo = discovered(work);
    assert_eq!(remote(&repo).unwrap(), None, "no remote");
    git(work, &["remote", "add", "mirror", "https://example.com/mirror.git"]);
    assert_eq!(
        remote(&repo).unwrap(),
        Some(("mirror".into(), "https://example.com/mirror.git".into()))
    );
    git(work, &["remote", "add", "origin", "https://example.com/origin.git"]);
    assert_eq!(
        remote(&repo).unwrap(),
        Some(("origin".into(), "https://example.com/origin.git".into()))
    );
    git(work, &["remote", "add", "fork", "https://example.com/fork.git"]);
    git(work, &["config", "branch.main.remote", "fork"]);
    git(work, &["config", "branch.main.merge", "refs/heads/main"]);
    assert_eq!(
        remote(&repo).unwrap(),
        Some(("fork".into(), "https://example.com/fork.git".into()))
    );
}
