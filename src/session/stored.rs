//! The record on disk in the layout Tapa shares (phase 15 G6): each window with its workspaces in their order and the
//! one that shows, each workspace with its folder, name and what its tabs show, stored plain (A4). The record of the
//! releases before it, in the state's `openWindows`, is read while there is no file and left in place, so an earlier
//! release still finds its windows.

use std::path::PathBuf;

use ide_core::settings::{State, StateKey};
use ide_restore::store::{self, Plain};
use ide_restore::{Saved, SavedWindow, SavedWorkspace, VERSION};

use super::WindowRecord;

/// The file of the record in the data folder.
const FILE: &str = "windows.json";
/// How many records that could not be read stay beside the file, the newest ones.
const UNREADABLE_KEPT: usize = 3;

/// The record of the releases before the shared layout, which a launch takes over once.
pub(super) const OPEN_WINDOWS: StateKey<Vec<WindowRecord>> = StateKey::new("openWindows", Vec::new);

fn folder() -> PathBuf {
    ide_core::paths::data_dir()
}

/// The windows the last run recorded, in the order they opened; the record of an earlier release when there is no
/// file yet.
pub(super) fn load(state: &mut State) -> Vec<WindowRecord> {
    let folder = folder();
    if !folder.join(FILE).exists() {
        return state.get(&OPEN_WINDOWS);
    }
    match store::load(&folder, FILE, &Plain, UNREADABLE_KEPT) {
        Ok(Some(saved)) => records(saved),
        Ok(None) | Err(store::NotNow) => Vec::new(),
    }
}

/// Writes `windows` over the record.
pub(super) fn write(windows: &[WindowRecord]) -> std::io::Result<()> {
    store::write(&folder().join(FILE), &saved(windows), &Plain).map_err(std::io::Error::other)
}

/// `records` in the shared layout: the workspaces of a group, which follow one another, in one window, each other
/// record a window of its own.
pub(super) fn saved(records: &[WindowRecord]) -> Saved {
    let mut windows: Vec<SavedWindow> = Vec::new();
    let mut last_group = None;
    for record in records {
        let workspace = SavedWorkspace {
            name: record.name.clone(),
            documents: record.tabs.clone(),
            document: record.selected,
            remote: record.remote.clone(),
            ..SavedWorkspace::new(record.project.clone().unwrap_or_default())
        };
        match (record.group, windows.last_mut()) {
            (Some(group), Some(window)) if last_group == Some(group) => {
                if record.shown {
                    window.selected = Some(window.workspaces.len());
                }
                window.workspaces.push(workspace);
            }
            _ => windows.push(SavedWindow {
                frame: None,
                workspaces: vec![workspace],
                selected: (record.group.is_none() || record.shown).then_some(0),
                sidebar_hidden: false,
                sidebar_width: None,
                without_scratch: true,
                grouped: record.group.is_some(),
            }),
        }
        last_group = record.group;
    }
    Saved {
        version: VERSION,
        windows,
    }
}

/// The records of `saved`: a window of more than one workspace is a group, numbered in their order.
pub(super) fn records(saved: Saved) -> Vec<WindowRecord> {
    let mut records = Vec::new();
    let mut groups = 0;
    for window in saved.windows {
        let grouped = window.grouped || window.workspaces.len() > 1;
        for (index, workspace) in window.workspaces.into_iter().enumerate() {
            records.push(WindowRecord {
                project: (!workspace.base.as_os_str().is_empty()).then_some(workspace.base),
                tabs: workspace.documents,
                selected: workspace.document,
                group: grouped.then_some(groups),
                name: workspace.name,
                shown: grouped && window.selected == Some(index),
                remote: workspace.remote,
            });
        }
        if grouped {
            groups += 1;
        }
    }
    records
}

#[cfg(test)]
mod tests {
    use super::super::TabRecord;
    use super::*;

    fn record(project: Option<&str>, group: Option<usize>, shown: bool) -> WindowRecord {
        WindowRecord {
            project: project.map(PathBuf::from),
            tabs: vec![
                TabRecord::Welcome,
                TabRecord::Editor {
                    path: None,
                    recovery: "r1".into(),
                },
            ],
            selected: Some(1),
            group,
            name: group.map(|group| format!("Kunde {group}")),
            shown,
            remote: None,
        }
    }

    #[test]
    fn groups_and_windows_of_their_own_survive_the_shared_layout() {
        let records = vec![
            record(Some("/src/a"), None, false),
            record(Some("/src/b"), Some(0), false),
            record(Some("/src/c"), Some(0), true),
            record(None, None, false),
            record(Some("/src/d"), Some(1), true),
            record(Some("/src/e"), Some(1), false),
        ];
        let saved = saved(&records);
        assert_eq!(
            saved.windows.len(),
            4,
            "a window for each group and each window of its own"
        );
        assert_eq!(saved.windows[1].selected, Some(1), "the workspace that showed");
        assert_eq!(
            saved.windows[2].workspaces[0].base,
            PathBuf::new(),
            "a window without a folder"
        );
        let plain = serde_json::to_vec(&saved).unwrap();
        let back = records_of(&plain);
        assert_eq!(back, records);
    }

    #[test]
    fn the_record_of_an_earlier_release_reads_as_before() {
        let old = serde_json::json!([
            { "project": "/src/a", "tabs": [{ "kind": "welcome" }], "selected": 0 },
            { "project": "/src/b", "tabs": [{ "kind": "editor", "path": "/src/b/x.rs", "recovery": "c1" }],
              "selected": 0, "group": 0, "name": "B", "shown": true },
            { "project": "/src/c", "tabs": [], "group": 0 },
        ]);
        let records: Vec<WindowRecord> = serde_json::from_value(old).unwrap();
        let back = records_of(&serde_json::to_vec(&saved(&records)).unwrap());
        assert_eq!(
            back, records,
            "migrated without losing a window, its group, name or tabs"
        );
    }

    #[test]
    fn a_group_of_one_workspace_stays_a_group_with_its_name() {
        let records = vec![record(Some("/src/b"), Some(3), true)];
        let back = records_of(&serde_json::to_vec(&saved(&records)).unwrap());
        assert_eq!(back[0].group, Some(0));
        assert_eq!(back[0].name.as_deref(), Some("Kunde 3"));
        assert!(back[0].shown);
        assert_eq!(back[0].tabs, records[0].tabs);
    }

    #[test]
    fn a_remote_workspace_comes_back_on_its_machine_and_folder() {
        let mut remote = record(Some("/cache/remote/a1"), Some(0), true);
        remote.remote = Some(ide_remote::Target {
            host: "build".into(),
            port: Some(2222),
            user: Some("dev".into()),
            folder: "src/app".into(),
        });
        let records = vec![record(Some("/src/b"), Some(0), false), remote];
        let back = records_of(&serde_json::to_vec(&saved(&records)).unwrap());
        assert_eq!(back, records);
        assert_eq!(back[0].remote, None, "a local workspace stays local");
    }

    fn records_of(plain: &[u8]) -> Vec<WindowRecord> {
        records(ide_restore::read(plain).unwrap())
    }
}
