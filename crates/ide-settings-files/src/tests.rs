use serde_json::Value;

use super::*;

fn write_file(folder: &Path, file: &DeviceFile) {
    let bytes = serde_json::to_vec_pretty(file).unwrap();
    std::fs::write(folder.join(format!("{}.json", file.device)), bytes).unwrap();
}

/// What the Mac `mine` decides, where every setting is shared.
fn decide(folder: &Path, local: &Local) -> Result<Decided, SyncError> {
    round_in(
        folder,
        "mine",
        local,
        |_| true,
        |path| std::fs::read(path).map_err(SyncError::Io),
    )
}

/// A round of the Mac `mine` that applies everything.
fn round(folder: &Path, local: &Local) -> Round {
    let decided = decide(folder, local).unwrap();
    write_own(folder, &decided.round.own, decided.written.as_deref(), |path, bytes| {
        std::fs::write(path, bytes).map_err(SyncError::Io)
    })
    .unwrap();
    decided.round
}

#[test]
fn a_round_writes_this_macs_file_and_leaves_out_a_mac_of_a_newer_version() {
    let dir = ide_core::testing::Scratch::new("sync-round");
    let folder = dir.path();
    write_file(folder, &DeviceFile::empty("other", Settings::schema_version() + 1));
    std::fs::write(folder.join("notes.txt"), "not a device file").unwrap();
    std::fs::write(folder.join("broken.json"), "{").unwrap();
    let round = round(folder, &Local::default());
    assert_eq!(round.own.device, "mine");
    assert_eq!(round.newer, ["other"]);
    let written: DeviceFile = serde_json::from_slice(&std::fs::read(folder.join("mine.json")).unwrap()).unwrap();
    assert_eq!(written.device, "mine");
}

#[test]
fn a_second_round_reads_this_macs_own_file_back() {
    let dir = ide_core::testing::Scratch::new("sync-again");
    let folder = dir.path();
    let first = round(folder, &Local::default());
    let second = round(folder, &Local::default());
    assert_eq!(second.own.device, first.own.device);
    assert!(second.newer.is_empty());
    let files: Vec<_> = std::fs::read_dir(folder).unwrap().flatten().collect();
    assert_eq!(files.len(), 1, "one file per Mac");
}

#[test]
fn a_folder_that_cannot_be_read_fails_the_round_with_why() {
    let dir = ide_core::testing::Scratch::new("sync-missing");
    let Err(error) = decide(&dir.path().join("missing"), &Local::default()) else {
        panic!("a missing folder is no round");
    };
    assert!(matches!(error, SyncError::Io(_)));
    assert!(!error.explain().is_empty());
}

#[test]
fn every_failure_of_a_round_explains_itself() {
    let encode = serde_json::from_str::<Value>("{").unwrap_err();
    let failures = [
        SyncError::TimedOut,
        SyncError::Encode(encode),
        SyncError::Coordinator("refused".into()),
        SyncError::NotRead,
        SyncError::NotWritten,
        SyncError::Waits("keybindings.json".into()),
        SyncError::NoThread(ide_core::explain::Explained("no thread".into())),
    ];
    for failure in failures {
        assert!(!failure.explain().is_empty(), "{failure:?}");
    }
}

#[test]
fn a_mac_keeps_its_id_and_makes_none_it_cannot_keep() {
    let dir = ide_core::testing::Scratch::new("sync-id");
    let path = dir.path().join("device-id");
    let id = device_id_in(&path, "mac-a").unwrap();
    assert_eq!(id.len(), 16);
    assert_eq!(device_id_in(&path, "mac-a").unwrap(), id);
    assert!(device_id_in(dir.path(), "mac-a").is_err(), "a folder in its place");
}

#[test]
fn an_id_that_came_from_another_mac_is_replaced() {
    let dir = ide_core::testing::Scratch::new("sync-id-moved");
    let path = dir.path().join("device-id");
    let first = device_id_in(&path, "mac-a").unwrap();
    assert_eq!(device_id_in(&path, "mac-a").unwrap(), first);
    let second = device_id_in(&path, "mac-b").unwrap();
    assert_ne!(second, first, "two Macs would write one file");
    assert_eq!(device_id_in(&path, "mac-b").unwrap(), second);
    for entry in std::fs::read_dir(dir.path()).unwrap() {
        let kept = std::fs::read_to_string(entry.unwrap().path()).unwrap();
        assert!(!kept.contains("mac-"), "the machine itself is kept: {kept}");
    }
}

#[test]
fn an_id_that_names_no_machine_is_replaced_once() {
    let dir = ide_core::testing::Scratch::new("sync-id-shared");
    let path = dir.path().join("device-id");
    std::fs::write(&path, "0123456789abcdef").unwrap();
    let id = device_id_in(&path, "mac-a").unwrap();
    assert_ne!(id, "0123456789abcdef", "another Mac may have it too");
    assert_eq!(device_id_in(&path, "mac-a").unwrap(), id);
}

#[test]
fn shortcuts_that_cannot_be_read_wait_and_keep_what_the_other_macs_know_of_them() {
    let dir = ide_core::testing::Scratch::new("sync-unreadable");
    let (folder, keybindings) = (dir.path().join("cloud"), dir.path().join("keybindings.json"));
    std::fs::create_dir(&folder).unwrap();
    let settings = Settings::load(dir.path().join("settings.json"));
    std::fs::write(&keybindings, r#"{"tab.new": "alt+cmd+t"}"#).unwrap();
    let known = round(&folder, &Local::read(&settings, &keybindings));
    assert!(known.own.entries.contains_key("keybinding:tab.new"));

    std::fs::write(&keybindings, r#"{"tab.new": "alt+cmd+t","#).unwrap();
    let local = Local::read(&settings, &keybindings);
    assert!(local.waits().is_some_and(|why| why.contains("keybindings.json")));
    let decided = decide(&folder, &local).unwrap();
    assert_eq!(decided.round.own.entries, known.own.entries, "not announced as removed");
    assert_eq!(decided.waits, decided.shortcuts);
    let change = [("tab.new".to_string(), Some(Value::from("cmd+t")))];
    assert!(apply_shortcuts(&keybindings, &change).is_err());
    let kept = std::fs::read_to_string(&keybindings).unwrap();
    assert_eq!(kept, r#"{"tab.new": "alt+cmd+t","#, "not written over");
}

#[test]
fn a_settings_file_that_cannot_be_read_announces_nothing_as_removed() {
    let dir = ide_core::testing::Scratch::new("sync-damaged");
    let path = dir.path().join("settings.json");
    std::fs::write(&path, r#"{"fontSize": 14,"#).unwrap();
    let local = Local::read(&Settings::load(path), &dir.path().join("keybindings.json"));
    assert!(local.settings.is_some() && !local.shares("fontSize", |_| true));
    assert!(
        local.shares("keybinding:tab.new", |_| false),
        "a missing file holds no shortcuts"
    );
    let folder = dir.path().join("cloud");
    std::fs::create_dir(&folder).unwrap();
    let refused = decide(&folder, &local).unwrap_err();
    assert!(
        matches!(refused, SyncError::Waits(_)),
        "no first stock of what is unknown: {refused:?}"
    );
}

#[test]
fn synced_shortcuts_join_those_in_a_linked_file_which_stays_a_link() {
    let dir = ide_core::testing::Scratch::new("sync-link");
    let (real, link) = (dir.path().join("dotfile.json"), dir.path().join("keybindings.json"));
    std::fs::write(&real, r#"{"tab.new": "alt+cmd+t", "tab.close": "cmd+k"}"#).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let changes = [
        ("view.wrap".to_string(), Some(Value::from("alt+w"))),
        ("tab.close".to_string(), None),
    ];
    apply_shortcuts(&link, &changes).unwrap();
    assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
    let written: Value = serde_json::from_slice(&std::fs::read(&real).unwrap()).unwrap();
    assert_eq!(
        written,
        serde_json::json!({"tab.new": "alt+cmd+t", "view.wrap": "alt+w"})
    );
}

#[test]
fn a_change_the_settings_do_not_show_is_taken_out_of_this_macs_file() {
    let dir = ide_core::testing::Scratch::new("sync-confirm");
    let folder = dir.path().join("cloud");
    std::fs::create_dir(&folder).unwrap();
    let clock = ide_settings_sync::Clock { counter: 5, wall: 1 };
    let mut other = DeviceFile::empty("other", Settings::schema_version());
    for name in ["minimap", "emmet"] {
        let value = Some(Value::from(true));
        other
            .entries
            .insert(name.into(), ide_settings_sync::Entry { value, clock });
    }
    write_file(&folder, &other);
    let mut round = decide(&folder, &Local::default()).unwrap().round;
    let changes = std::mem::take(&mut round.apply);
    let path = dir.path().join("settings.json");
    std::fs::write(&path, r#"{"minimap": true}"#).unwrap();
    confirm(&mut round, &changes, &Settings::load(path));
    assert!(round.own.entries.contains_key("minimap"));
    assert!(!round.own.entries.contains_key("emmet"));
}

#[test]
fn a_setting_changed_here_while_the_round_read_stays_and_is_announced_next() {
    let dir = ide_core::testing::Scratch::new("sync-changed-meanwhile");
    let folder = dir.path();
    let local = |size: u64, wrap: bool| {
        let mut local = Local::default();
        local.values.insert("fontSize".into(), size.into());
        local.values.insert("wrap".into(), wrap.into());
        local
    };
    let before = round(folder, &local(12, false)).own;
    let mut other = DeviceFile::empty("other", Settings::schema_version());
    let clock = ide_settings_sync::Clock { counter: 5, wall: 1 };
    for (name, value) in [("fontSize", Value::from(14)), ("wrap", Value::from(true))] {
        let value = Some(value);
        other
            .entries
            .insert(name.into(), ide_settings_sync::Entry { value, clock });
    }
    write_file(folder, &other);

    let read = local(12, false);
    let mut decided = decide(folder, &read).unwrap();
    let changes = std::mem::take(&mut decided.round.apply);
    assert_eq!(changes.len(), 2);
    let now = local(16, false);
    let due = still_due(&mut decided.round, changes, &read.values, &now.values);
    assert_eq!(due, [("wrap".to_owned(), Some(Value::from(true)))]);
    assert_eq!(
        decided.round.own.entries["fontSize"], before.entries["fontSize"],
        "this Mac's file does not name the change it did not take over"
    );
    write_file(folder, &decided.round.own);

    let next = round(folder, &local(16, true));
    assert!(next.apply.is_empty(), "the change made here wins: {:?}", next.apply);
    assert_eq!(next.own.entries["fontSize"].value, Some(Value::from(16)));
    assert!(next.own.entries["fontSize"].clock > clock);
}
