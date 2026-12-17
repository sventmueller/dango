use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;

use super::super::Tabs;
use super::super::owned::{Asker, Remembered};
use super::*;

fn started(file: &Path) -> Tabs {
    let tabs = Tabs::default();
    tabs.use_trust(Arc::new(Remembered::default()));
    tabs.keep_in(file.to_path_buf());
    tabs
}

fn add_workspace(tabs: &Tabs, dir: &Path, name: &str) {
    let folder = dir.join(name);
    std::fs::create_dir_all(&folder).expect("a folder");
    let new = ide_wire::NewWorkspace {
        folder,
        name: None,
        make_folder: false,
        trust: false,
    };
    tabs.create(new, dir, Asker::Client).expect("made");
}

#[test]
fn the_epoch_stays_over_a_restart_and_changes_once_the_state_starts_from_its_backup() {
    let dir = ide_core::testing::Scratch::new("stored-epoch");
    let file = dir.path().join("server-state.json");
    let first = started(&file);
    add_workspace(&first, dir.path(), "app");
    let epoch = first.kept().epoch;
    assert!(!epoch.is_empty());
    drop(first);
    let again = started(&file);
    assert_eq!(again.kept().epoch, epoch, "an ordinary restart keeps it (C16)");
    let list = again.list();
    drop(again);

    std::fs::write(&file, b"{\"version\":3,\"workspaces\":[").expect("damaged");
    let recovered = started(&file);
    assert_eq!(recovered.list(), list, "the backup after the last save");
    assert_ne!(
        recovered.kept().epoch,
        epoch,
        "clients register again instead of closing (F15)"
    );
}

#[test]
fn the_backup_follows_every_save() {
    let dir = ide_core::testing::Scratch::new("stored-backup");
    let file = dir.path().join("server-state.json");
    let tabs = started(&file);
    add_workspace(&tabs, dir.path(), "one");
    add_workspace(&tabs, dir.path(), "two");
    let backup: Kept = serde_json::from_slice(&std::fs::read(backup_of(&file)).expect("a backup")).expect("reads");
    assert_eq!(
        backup.workspaces.len(),
        2,
        "refreshed after the save, not only at the start (F15)"
    );
    drop(tabs);

    std::fs::remove_file(&file).expect("lost");
    let recovered = started(&file);
    assert_eq!(
        recovered.list().workspaces.len(),
        2,
        "a lost file comes back from the backup"
    );
}

#[test]
fn a_state_that_cannot_be_read_is_never_written_over() {
    let dir = ide_core::testing::Scratch::new("stored-unreadable");
    let file = dir.path().join("server-state.json");
    let tabs = started(&file);
    add_workspace(&tabs, dir.path(), "app");
    drop(tabs);
    let held = std::fs::read(&file).expect("written");
    std::fs::remove_file(backup_of(&file)).expect("no backup");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).expect("unreadable");

    let blind = started(&file);
    add_workspace(&blind, dir.path(), "other");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).expect("readable");
    assert_eq!(
        std::fs::read(&file).expect("still there"),
        held,
        "not replaced by an empty state (C25)"
    );
    let again = started(&file);
    assert_eq!(again.list().workspaces.len(), 1, "read once it can be");
}

#[test]
fn session_numbers_never_repeat_even_when_the_state_is_lost() {
    let dir = ide_core::testing::Scratch::new("stored-sessions");
    let file = dir.path().join("server-state.json");
    let tabs = started(&file);
    let floor = tabs.kept().sessions;
    assert!(floor > ide_wire::SERVER_SESSIONS);
    tabs.numbered(floor + 5);
    drop(tabs);
    std::fs::remove_file(&file).expect("lost");
    std::fs::remove_file(backup_of(&file)).expect("lost too");
    let fresh = started(&file);
    assert!(
        fresh.kept().sessions >= floor,
        "a later start numbers from its own time, past an earlier run's numbers (C16)"
    );
    assert!(
        Tabs::default().kept().sessions >= floor,
        "also before the state is read"
    );
}
