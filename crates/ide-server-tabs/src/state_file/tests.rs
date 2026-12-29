use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;

use super::super::Tabs;
use super::super::workspace_list::Remembered;
use super::*;
use ide_server_common::origin::Origin;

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
    tabs.create(new, dir, &Origin::Local.asker()).expect("made");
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
    tabs.flush();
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

#[test]
fn what_a_newer_version_kept_survives_this_ones_saves() {
    let dir = ide_core::testing::Scratch::new("stored-newer");
    let file = dir.path().join("server-state.json");
    let tabs = started(&file);
    add_workspace(&tabs, dir.path(), "app");
    drop(tabs);
    let read = || serde_json::from_slice::<Value>(&std::fs::read(&file).expect("a state")).expect("JSON");
    let hologram = serde_json::json!({"kind": "Hologram", "depth": 3});
    let dream = serde_json::json!({"id": "w9", "folder": {"dream": true}});
    let mut newer = read();
    newer["mood"] = "calm".into();
    newer["workspaces"][0]["mood"] = "busy".into();
    newer["workspaces"][0]["tabs"] = serde_json::json!([hologram]);
    let workspaces = newer["workspaces"].as_array_mut().expect("the list");
    workspaces.push(dream.clone());
    std::fs::write(&file, newer.to_string()).expect("written");

    for name in ["two", "three"] {
        let tabs = started(&file);
        assert_eq!(tabs.kept().epoch, newer["epoch"], "the file counts as whole");
        add_workspace(&tabs, dir.path(), name);
        let kept = read();
        assert_eq!(
            (&kept["mood"], &kept["workspaces"][0]["mood"]),
            (&"calm".into(), &"busy".into())
        );
        assert_eq!(kept["workspaces"][0]["unread"], serde_json::json!([hologram]));
        assert_eq!(kept["unread"], serde_json::json!([dream]));
    }
    assert_eq!(started(&file).list().workspaces.len(), 3, "those it can read are shown");
}

#[test]
fn a_terminal_is_kept_without_its_environment() {
    let spec = ide_wire::TerminalSpec {
        program: ide_wire::TerminalProgram::LoginShell("/bin/zsh".into()),
        cwd: "/".into(),
        columns: 80,
        rows: 24,
        env: vec![("TOKEN".into(), "secret".into())],
        shell_integration: true,
        ssh_integration: false,
        scrollback: 1000,
        name: None,
    };
    let written = serde_json::to_string(&crate::Start::Terminal(spec.clone())).expect("writes");
    assert!(!written.contains("TOKEN") && !written.contains("secret"), "{written}");
    let read: crate::Start = serde_json::from_str(&written).expect("reads");
    let kept = ide_wire::TerminalSpec {
        env: Vec::new(),
        ..spec
    };
    assert_eq!(read, crate::Start::Terminal(kept));
}
