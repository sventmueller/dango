use std::path::Path;

use ide_companion::Detail;

use super::*;
use crate::Hub;
use crate::cloud::snapshot::tests::start_claude;

fn git(dir: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// A repository in `dir` with one commit of `a.txt`, without hooks or signing.
fn repository(dir: &Path) {
    git(dir, &["init", "-q", "-b", "main"]);
    let hooks = dir.join(".git").join("no-hooks").display().to_string();
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.com"),
        ("commit.gpgsign", "false"),
        ("core.hooksPath", hooks.as_str()),
    ] {
        git(dir, &["config", key, value]);
    }
    std::fs::write(dir.join("a.txt"), "one\n").expect("writes");
    git(dir, &["add", "a.txt"]);
    git(dir, &["commit", "-q", "-m", "first"]);
}

/// Takes a checkpoint of `folder` for the thread of session `id`, as its feed would have.
fn checkpoint(hub: &Hub, id: u64, folder: &Path) {
    let thread = crate::sessions::checkpoints(hub.agents(), id)
        .and_then(|kept| kept.thread)
        .expect("the session has a thread");
    let env = vec![("PATH".to_owned(), "/usr/bin:/bin".to_owned())];
    let git = ide_git::Git::new(ide_process::Supervisor::global(), env);
    let checkpoints = ide_git::Checkpoints::open(&git, folder).expect("opens");
    let thread = ide_git::CheckpointThread::new(thread).expect("a thread name");
    checkpoints.create(&thread, "before", &[]).expect("taken");
}

#[test]
fn a_session_without_checkpoints_says_so_with_the_head_it_sees() {
    let dir = ide_core::testing::Scratch::new("changes-none");
    repository(dir.path());
    let hub = Hub::new("9.9.9", |_| {});
    let id = start_claude(&hub, dir.path());
    let Handled::Detail(Detail::Changes(changes)) = changes(&hub, id) else {
        panic!("no changes");
    };
    assert!(changes.checkpoints.is_empty());
    assert_eq!(
        changes.reason.as_deref(),
        Some(t("Der Thread hat noch keine Checkpoints."))
    );
    assert_eq!(changes.head, git(dir.path(), &["rev-parse", "HEAD"]));
    assert_eq!(diff(&hub, id, "1", "a.txt"), no_checkpoint());
    assert_eq!(restore(&hub, id, "1", &changes.head), no_checkpoint());
}

#[test]
fn checkpoints_that_cannot_be_read_are_not_told_as_missing() {
    let dir = ide_core::testing::Scratch::new("changes-unread");
    let hub = Hub::new("9.9.9", |_| {});
    let id = start_claude(&hub, dir.path());
    std::fs::remove_dir_all(dir.path()).expect("the folder goes");
    let told = diff(&hub, id, "1", "a.txt");
    assert!(matches!(told, Handled::Refused(_)), "{told:?}");
    assert_ne!(told, no_checkpoint());
}

#[test]
fn a_checkpoint_in_git_is_listed_diffed_and_restored_only_from_the_head_seen() {
    let dir = ide_core::testing::Scratch::new("changes-one");
    repository(dir.path());
    let hub = Hub::new("9.9.9", |_| {});
    let id = start_claude(&hub, dir.path());
    checkpoint(&hub, id, dir.path());
    std::fs::write(dir.path().join("a.txt"), "two\n").expect("writes");
    let Handled::Detail(Detail::Changes(changes)) = changes(&hub, id) else {
        panic!("no changes");
    };
    assert_eq!(changes.reason, None);
    assert_eq!(changes.checkpoints.len(), 1);
    let listed = &changes.checkpoints[0];
    assert_eq!((listed.id.as_str(), listed.title.as_str()), ("1", "before"));
    assert!(
        listed.files.iter().any(|file| file.path == "a.txt"),
        "{:?}",
        listed.files
    );
    let Handled::Detail(Detail::Diff(shown)) = diff(&hub, id, "1", "a.txt") else {
        panic!("no diff");
    };
    assert_eq!(shown.path, "a.txt");
    assert!(!shown.lines.is_empty());
    assert_eq!(
        diff(&hub, id, "1", "../outside"),
        refused(t("Der Pfad liegt außerhalb des Projekts."))
    );
    assert_eq!(diff(&hub, id, "9", "a.txt"), no_checkpoint());
    assert_eq!(
        restore(&hub, id, "1", "not-the-head"),
        refused(t("Der Stand hat sich auf dem Server geändert. Bitte neu laden."))
    );
    let restored = restore(&hub, id, "1", &changes.head);
    assert!(
        matches!(&restored, Handled::Done | Handled::Refused(_)) && restored != gone() && restored != no_checkpoint(),
        "{restored:?}"
    );
}

#[test]
fn sessions_the_server_does_not_run_have_no_changes() {
    let hub = Hub::new("9.9.9", |_| {});
    assert_eq!(changes(&hub, 3), gone());
    assert_eq!(diff(&hub, 3, "1", "a.txt"), gone());
    assert_eq!(restore(&hub, 3, "1", ""), gone());
}
