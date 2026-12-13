use std::path::{Path, PathBuf};

use ide_companion::Device;
use ide_wire::HeldWorkspace;

use super::*;
use crate::cloud::snapshot::tests::identity;

fn git(dir: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// A repository with one commit of `a.txt`, which then changed, and an untracked `b.txt`.
fn repository(scratch: &ide_core::testing::Scratch) -> PathBuf {
    let work = scratch.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "-q", "-b", "main"]);
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.com"),
        ("commit.gpgsign", "false"),
        ("core.hooksPath", "/dev/null"),
    ] {
        git(&work, &["config", key, value]);
    }
    std::fs::write(work.join("a.txt"), "one\n").unwrap();
    git(&work, &["add", "a.txt"]);
    git(&work, &["commit", "-q", "-m", "first"]);
    std::fs::write(work.join("a.txt"), "one\ntwo\n").unwrap();
    std::fs::write(work.join("b.txt"), "new\n").unwrap();
    work
}

/// A Linux server's hub holding `folder` for a Mac, trusted or not.
fn held(folder: &Path, trusted: bool) -> std::sync::Arc<Hub> {
    let hub = Hub::new("9.9.9", |_| {});
    let workspace = HeldWorkspace {
        folder: folder.to_path_buf(),
        name: "work".into(),
        trusted,
    };
    hub.tabs().hold("Mac", vec![workspace], Path::new("/"), false);
    hub
}

fn ask(hub: &Hub, action: &Action) -> Handled {
    carry_out(hub, &identity(Device::Linux), &[], action).expect("a Git action")
}

#[test]
fn the_server_shows_a_held_workspaces_branch_and_changes() {
    let scratch = ide_core::testing::Scratch::new("server-git-status");
    let work = repository(&scratch);
    let hub = held(&work, false);
    let id = identity(Device::Linux).ids().workspace(&work);
    let Handled::Detail(Detail::Git(view)) = ask(&hub, &Action::Fetch(Want::Git { workspace: id.clone() })) else {
        panic!("no Git view");
    };
    assert_eq!(view.branch.as_deref(), Some("main"));
    assert_eq!(view.head, git(&work, &["rev-parse", "HEAD"]));
    let files: Vec<&str> = view.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(files, ["a.txt", "b.txt"]);
    assert!(!view.trusted && view.reason.is_none());
    let diff = Action::Fetch(Want::WorkingDiff {
        workspace: id.clone(),
        file: "a.txt".into(),
    });
    assert!(matches!(ask(&hub, &diff), Handled::Detail(Detail::Diff(_))));
    let outside = Action::Fetch(Want::WorkingDiff {
        workspace: id,
        file: ".git/config".into(),
    });
    assert_eq!(
        ask(&hub, &outside),
        refused(t("Der Pfad liegt außerhalb des Projekts."))
    );
}

#[test]
fn a_commit_needs_trust_and_the_head_the_iphone_saw() {
    let scratch = ide_core::testing::Scratch::new("server-git-commit");
    let work = repository(&scratch);
    let id = identity(Device::Linux).ids().workspace(&work);
    let head = git(&work, &["rev-parse", "HEAD"]);
    let commit = |head: &str| Action::Commit {
        workspace: id.clone(),
        message: "second".into(),
        head: head.to_owned(),
    };
    assert_eq!(ask(&held(&work, false), &commit(&head)), refused(not_trusted()));
    let hub = held(&work, true);
    assert_eq!(ask(&hub, &commit("0000")), refused(Here::Server.stale()));
    assert_eq!(ask(&hub, &commit(&head)), Handled::Done);
    assert_eq!(git(&work, &["log", "-1", "--format=%s"]), "second");
    assert_eq!(git(&work, &["status", "--porcelain"]), "");
    let push = Action::Push {
        workspace: id,
        head: git(&work, &["rev-parse", "HEAD"]),
    };
    assert_eq!(ask(&hub, &push), refused(t("Das Repository hat kein Remote.")));
}

#[test]
fn other_actions_are_not_git() {
    let hub = Hub::new("9.9.9", |_| {});
    let stop = Action::Stop { session: "x".into() };
    assert!(carry_out(&hub, &identity(Device::Linux), &[], &stop).is_none());
}
