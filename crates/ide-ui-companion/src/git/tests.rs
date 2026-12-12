use super::*;
use crate::testing::{git, repository};

fn entry(kind: EntryKind, index: FileState, worktree: FileState) -> StatusEntry {
    StatusEntry {
        path: PathBuf::from("a"),
        kind,
        index,
        worktree,
        submodule: None,
    }
}

#[test]
fn status_entries_name_their_change() {
    use FileState::{Added, Deleted, Modified, Unmodified};
    assert_eq!(
        change_of(&entry(EntryKind::Untracked, Unmodified, Unmodified)),
        Change::Untracked
    );
    assert_eq!(change_of(&entry(EntryKind::Ordinary, Added, Modified)), Change::Added);
    assert_eq!(
        change_of(&entry(EntryKind::Ordinary, Unmodified, Deleted)),
        Change::Deleted
    );
    assert_eq!(
        change_of(&entry(EntryKind::Ordinary, Modified, Unmodified)),
        Change::Modified
    );
    let renamed = EntryKind::Renamed {
        from: PathBuf::from("b"),
        score: 90,
    };
    assert_eq!(
        change_of(&entry(renamed, FileState::Renamed, Unmodified)),
        Change::Renamed
    );
}

#[test]
fn staged_key_files_count_unless_they_are_deleted() {
    let staged = |path: &str, index: FileState| StatusEntry {
        path: PathBuf::from(path),
        ..entry(EntryKind::Ordinary, index, FileState::Unmodified)
    };
    let entries = [
        staged(".env", FileState::Added),
        staged("deploy/.aws/credentials", FileState::Modified),
        staged("old.pem", FileState::Deleted),
        staged("src/main.rs", FileState::Added),
        staged("id_rsa", FileState::Unmodified),
    ];
    assert_eq!(secret_files(&entries), 2);
}

#[cfg(feature = "secrets")]
#[test]
fn a_failed_or_finding_secrets_check_refuses() {
    assert_eq!(scanned(Ok(SecretScan::Clean)).ok(), Some(true));
    assert_eq!(scanned(Ok(SecretScan::NotInstalled)).ok(), Some(false));
    assert!(scanned(Ok(SecretScan::Found(Vec::new()))).is_err());
    assert!(scanned(Err(ide_git::Error::GitMissing)).is_err());
}

#[test]
fn the_status_names_the_branch_its_head_and_the_changed_files_with_their_lines() {
    let work = repository("git-status");
    std::fs::write(work.join("a.txt"), "one\ntwo\n").unwrap();
    std::fs::write(work.join("b.txt"), "new\n").unwrap();
    let at = At::of_folder(work.clone(), true);
    assert_eq!(at.root(), work.as_path());
    let head = git(&work, &["rev-parse", "HEAD"]);
    assert_eq!(at.head(), head);
    let view = read_status(&at);
    assert_eq!(view.reason, None);
    assert_eq!(view.branch.as_deref(), Some("main"));
    assert_eq!(view.head, head);
    assert_eq!((view.upstream, view.ahead, view.behind), (None, 0, 0));
    assert!(view.trusted && view.repository.is_some());
    let a = view.files.iter().find(|f| f.path == "a.txt").unwrap();
    assert_eq!((a.change, a.added, a.removed), (Change::Modified, Some(1), Some(0)));
    let b = view.files.iter().find(|f| f.path == "b.txt").unwrap();
    assert_eq!(b.change, Change::Untracked);
}

#[test]
fn a_folder_outside_a_repository_has_a_reason_and_no_head() {
    let root = crate::testing::scratch("git-none");
    let at = At::of_folder(root, false);
    assert_eq!(at.head(), "");
    let view = read_status(&at);
    assert!(view.reason.is_some() && !view.trusted);
    assert!(view.files.is_empty() && view.branch.is_none());
}

#[test]
fn a_files_diff_shows_its_lines_and_a_key_file_none() {
    let work = repository("git-diff");
    std::fs::write(work.join("a.txt"), "one\ntwo\n").unwrap();
    let at = At::of_folder(work.clone(), true);
    let Detail::Diff(diff) = read_diff(&at, "a.txt").unwrap() else {
        panic!("a diff")
    };
    assert_eq!(diff.reason, None);
    assert!(
        diff.lines
            .iter()
            .any(|line| line.kind == ide_companion::DiffKind::Added && line.text == "two")
    );
    let Detail::Diff(unchanged) = read_diff(&at, "missing.txt").unwrap() else {
        panic!("a diff")
    };
    assert!(unchanged.lines.is_empty() && unchanged.reason.is_some());
    std::fs::write(work.join(".env"), "KEY=1\n").unwrap();
    assert_eq!(read_diff(&at, ".env").unwrap(), Detail::Diff(diff::view(".env", None)));
    let outside = At::of_folder(crate::testing::scratch("git-diff-none"), true);
    assert!(read_diff(&outside, "a.txt").is_err());
}

#[test]
fn a_commit_stages_everything_once_head_is_what_the_iphone_saw() {
    let work = repository("git-commit");
    let head = git(&work, &["rev-parse", "HEAD"]);
    std::fs::write(work.join("a.txt"), "one\ntwo\n").unwrap();
    std::fs::write(work.join("b.txt"), "new\n").unwrap();
    let at = At::of_folder(work.clone(), true);
    assert_eq!(commit_all(&at, "second", "0000"), Err(Explained(stale())));
    commit_all(&at, "second", &head).unwrap();
    assert_ne!(git(&work, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&work, &["log", "-1", "--format=%s"]), "second");
    assert_eq!(git(&work, &["status", "--porcelain"]), "", "b.txt went with it");
}

#[test]
fn a_commit_leaves_an_index_prepared_on_the_mac_alone() {
    let work = repository("git-staged");
    let head = git(&work, &["rev-parse", "HEAD"]);
    std::fs::write(work.join("a.txt"), "staged\n").unwrap();
    git(&work, &["add", "a.txt"]);
    std::fs::write(work.join("c.txt"), "c\n").unwrap();
    let at = At::of_folder(work.clone(), true);
    assert!(commit_all(&at, "mine", &head).is_err());
    assert_eq!(git(&work, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&work, &["status", "--porcelain"]), "M  a.txt\n?? c.txt");
}

#[cfg(not(feature = "secrets"))]
#[test]
fn a_commit_with_a_key_file_is_refused_and_unstaged() {
    let work = repository("git-secret");
    let head = git(&work, &["rev-parse", "HEAD"]);
    std::fs::write(work.join(".env"), "KEY=1\n").unwrap();
    let at = At::of_folder(work.clone(), true);
    assert!(commit_all(&at, "keys", &head).is_err());
    assert_eq!(git(&work, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&work, &["status", "--porcelain"]), "?? .env");
}

#[test]
fn a_push_without_upstream_goes_to_origin_and_sets_it() {
    let work = repository("git-push");
    let remote = work.parent().unwrap().join("remote.git");
    git(work.parent().unwrap(), &["init", "-q", "--bare", "remote.git"]);
    let at = At::of_folder(work.clone(), true);
    let head = git(&work, &["rev-parse", "HEAD"]);
    assert!(push_branch(&at, &head).is_err(), "no remote yet");
    git(&work, &["remote", "add", "origin", &remote.display().to_string()]);
    assert_eq!(push_branch(&at, "0000"), Err(Explained(stale())));
    push_branch(&at, &head).unwrap();
    assert_eq!(git(&remote, &["rev-parse", "main"]), head);
    assert_eq!(read_status(&at).upstream.as_deref(), Some("origin/main"));
    std::fs::write(work.join("a.txt"), "two\n").unwrap();
    commit_all(&at, "second", &head).unwrap();
    let second = git(&work, &["rev-parse", "HEAD"]);
    assert_eq!(read_status(&at).ahead, 1);
    push_branch(&at, &second).unwrap();
    assert_eq!(git(&remote, &["rev-parse", "main"]), second);
}

#[test]
fn commands_about_a_workspace_this_mac_lacks_or_does_not_trust_are_refused() {
    use crate::testing::{Room, answer, id_of, stage};
    use ide_companion::{Forwarded, Outcome};
    let root = crate::testing::scratch("git-refused");
    let stage = stage(vec![Room::new(1, Some(&root)).untrusted(), Room::new(2, None)]);
    let (cx, _) = stage.linked("mac");
    let refused = |why: String| Forwarded::refused(why);
    let (untrusted, rootless) = (id_of(&cx, "mac", 1), id_of(&cx, "mac", 2));
    let gone = refused(no_workspace().to_owned());

    let (sent, got) = answer();
    status(&cx, "mac", "mac-elsewhere", sent);
    assert_eq!(got.try_recv().ok(), Some(gone.clone()));
    let (sent, got) = answer();
    status(&cx, "mac", &rootless, sent);
    assert_eq!(got.try_recv().ok(), Some(gone.clone()), "a workspace without a folder");
    let (sent, got) = answer();
    diff(&cx, "mac", &untrusted, "../a.txt", sent);
    assert_eq!(got.try_recv().ok(), Some(refused(outside())));
    let (sent, got) = answer();
    diff(&cx, "mac", &untrusted, ".git/config", sent);
    assert_eq!(got.try_recv().ok(), Some(refused(outside())));
    let (sent, got) = answer();
    diff(&cx, "mac", "mac-elsewhere", "a.txt", sent);
    assert_eq!(got.try_recv().ok(), Some(gone.clone()));
    let (sent, got) = answer();
    commit(&cx, "mac", &untrusted, "message", "head", sent);
    assert_eq!(got.try_recv().ok(), Some(refused(not_trusted().to_owned())));
    let (sent, got) = answer();
    commit(&cx, "mac", "mac-elsewhere", "message", "head", sent);
    assert_eq!(got.try_recv().ok(), Some(gone.clone()));
    let (sent, got) = answer();
    push(&cx, "mac", &untrusted, "head", sent);
    assert_eq!(got.try_recv().ok(), Some(refused(not_trusted().to_owned())));
    let (sent, got) = answer();
    push(&cx, "mac", "mac-elsewhere", "head", sent);
    assert_eq!(
        got.try_recv().ok().map(|f| f.outcome),
        Some(Outcome::Refused(no_workspace().to_owned()))
    );
}

#[test]
fn a_commit_without_a_message_is_refused_and_one_with_goes_off_the_main_thread() {
    use crate::testing::{Room, answer, id_of, stage};
    let work = repository("git-message");
    let stage = stage(vec![Room::new(1, Some(&work))]);
    let (cx, _) = stage.linked("mac");
    let id = id_of(&cx, "mac", 1);
    let at = At::of(&cx, "mac", &id).unwrap();
    assert!(at.trusted && at.root() == work.as_path());
    let (sent, got) = answer();
    commit(&cx, "mac", &id, "  \n", "head", sent);
    assert!(matches!(
        got.try_recv().map(|f| f.outcome),
        Ok(ide_companion::Outcome::Refused(_))
    ));
    let (sent, got) = answer();
    commit(&cx, "mac", &id, "message", "head", sent);
    assert!(got.try_recv().is_err(), "the answer waits for the commit");
}
