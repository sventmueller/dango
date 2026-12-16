use std::collections::BTreeSet;

use serde_json::json;

use super::*;
use crate::DEFAULTS;

const TABLE: &[(&str, &str)] = &[("panel.tasks", "panel.tests"), ("edit.comment", "edit.toggleComment")];

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        other => panic!("no object: {other}"),
    }
}

#[test]
fn former_names_become_current_ones_and_unknown_keys_stay() {
    let entries = object(json!({"panel.tasks": "cmd+5", "mine.unknown": "cmd+k", "tab.new": "alt+cmd+t", "odd": 3}));
    let (migrated, changed) = migrate_with(entries, TABLE);
    assert!(changed);
    assert_eq!(
        Value::Object(migrated),
        json!({"panel.tests": "cmd+5", "mine.unknown": "cmd+k", "tab.new": "alt+cmd+t", "odd": 3})
    );
}

#[test]
fn on_a_collision_the_current_name_wins() {
    let entries = object(json!({"edit.comment": "cmd+;", "edit.toggleComment": "cmd+/"}));
    let (migrated, changed) = migrate_with(entries, TABLE);
    assert!(changed, "the former entry is dropped");
    assert_eq!(Value::Object(migrated), json!({"edit.toggleComment": "cmd+/"}));
}

#[test]
fn a_file_without_former_names_is_left_alone() {
    let entries = object(json!({"tab.new": "alt+cmd+t"}));
    let (migrated, changed) = migrate_with(entries.clone(), TABLE);
    assert_eq!((migrated, changed), (entries, false));
}

#[test]
fn a_migrated_file_is_rewritten_once_in_place() {
    let dir = ide_core::testing::scratch("keymap-migrate");
    let path = dir.join("keybindings.json");
    fs::write(&path, r#"{"panel.tasks": "cmd+5", "mine": ""}"#).unwrap();
    let read = read_entries_with(&path, TABLE).unwrap().unwrap();
    assert_eq!(Value::Object(read), json!({"panel.tests": "cmd+5", "mine": ""}));
    let written: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(written, json!({"panel.tests": "cmd+5", "mine": ""}));
    let names: Vec<_> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(names, ["keybindings.json"], "no scratch file stays behind");
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    read_entries_with(&path, TABLE).unwrap();
    assert_eq!(
        fs::metadata(&path).unwrap().modified().unwrap(),
        modified,
        "nothing left to migrate"
    );

    assert!(matches!(read_entries_with(&dir.join("missing.json"), TABLE), Ok(None)));
    fs::write(&path, "[1]").unwrap();
    assert!(read_entries_with(&path, TABLE).is_err());
}

#[test]
fn every_command_ever_shipped_is_current_renamed_or_removed() {
    let current: BTreeSet<&str> = DEFAULTS.iter().map(|b| b.command).collect();
    let mut shipped = BTreeSet::new();
    let mut last = 0;
    for (revision, ids) in SHIPPED {
        assert!(*revision > last, "revisions only grow: {revision}");
        last = *revision;
        for id in *ids {
            assert!(shipped.insert(*id), "{id} is listed twice");
        }
    }
    for id in &current {
        assert!(
            shipped.contains(id),
            "{id} is missing from SHIPPED under a new revision"
        );
    }
    for id in shipped.difference(&current) {
        let renamed = RENAMED.iter().any(|(former, _)| former == id);
        assert!(
            renamed || REMOVED.contains(id),
            "{id} left the table without an entry in RENAMED or REMOVED"
        );
    }
    for (former, now) in RENAMED {
        assert!(shipped.contains(former) && !current.contains(former), "{former}");
        assert!(current.contains(now), "{former} becomes {now}, which the table lacks");
    }
    for id in REMOVED {
        assert!(shipped.contains(id) && !current.contains(id), "{id}");
    }
}

#[test]
fn a_linked_file_is_rewritten_where_it_lies_and_stays_linked() {
    use std::os::unix::fs::PermissionsExt;
    let dir = ide_core::testing::scratch("keymap-link");
    let dotfiles = dir.join("dotfiles");
    fs::create_dir_all(&dotfiles).unwrap();
    let real = dotfiles.join("keybindings.json");
    fs::write(&real, r#"{"panel.tasks": "cmd+5"}"#).unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
    let link = dir.join("keybindings.json");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    read_entries_with(&link, TABLE).unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    let written: Value = serde_json::from_str(&fs::read_to_string(&real).unwrap()).unwrap();
    assert_eq!(written, json!({"panel.tests": "cmd+5"}));
    assert_eq!(fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o600);
}

#[test]
fn a_file_that_cannot_be_rewritten_still_gives_its_migrated_entries() {
    use std::os::unix::fs::PermissionsExt;
    let dir = ide_core::testing::scratch("keymap-readonly");
    let folder = dir.join("locked");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("keybindings.json");
    fs::write(&path, r#"{"panel.tasks": "cmd+5"}"#).unwrap();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
    let read = read_entries_with(&path, TABLE);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    let error = read.unwrap_err();
    assert!(matches!(error, ReadError::NotRewritten { .. }));
    assert_eq!(
        Value::Object(error.migrated().unwrap()),
        json!({"panel.tests": "cmd+5"})
    );
}
