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
