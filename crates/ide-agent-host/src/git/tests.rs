use std::path::PathBuf;

use super::*;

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
    assert_eq!(scanned(Ok(SecretScan::Clean), Here::Mac).ok(), Some(true));
    assert_eq!(scanned(Ok(SecretScan::NotInstalled), Here::Mac).ok(), Some(false));
    assert!(scanned(Ok(SecretScan::Found(Vec::new())), Here::Server).is_err());
    assert!(scanned(Err(ide_git::Error::GitMissing), Here::Mac).is_err());
}

#[test]
fn a_commit_a_hook_refuses_can_be_tried_again() {
    use std::os::unix::fs::PermissionsExt;

    let scratch = ide_core::testing::scratch("companion-commit");
    let git = ide_git::Git::new(
        &ide_process::Supervisor::new(),
        vec![
            ("PATH".into(), "/usr/bin:/bin:/usr/sbin:/sbin".into()),
            ("HOME".into(), scratch.to_string_lossy().into_owned()),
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
    std::fs::write(root.join("a.txt"), "one\n").unwrap();
    let hooks = repo.git_dir().join("hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    let hook = hooks.join("pre-commit");
    std::fs::write(&hook, "#!/bin/sh\necho no >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();

    let head = head_of(&repo).unwrap();
    assert!(commit(&repo, "First", &head, Here::Mac).is_err());
    let status = repo
        .status(StatusOptions {
            untracked: Untracked::No,
            ignored: false,
        })
        .unwrap();
    assert!(
        status.entries.iter().all(|e| e.index == FileState::Unmodified),
        "nothing stays staged: {:?}",
        status.entries
    );

    std::fs::remove_file(&hook).unwrap();
    assert!(commit(&repo, "First", &head, Here::Mac).is_ok());
}

#[test]
fn an_address_is_shown_without_the_login_in_it() {
    for (url, shown) in [
        ("https://me:secret@example.org/a@b.git", "https://example.org/a@b.git"),
        ("ssh://git@example.org", "ssh://example.org"),
        ("git@example.org:me/shop.git", "git@example.org:me/shop.git"),
        ("/srv/shop.git", "/srv/shop.git"),
    ] {
        assert_eq!(without_login(url), shown);
    }
}
