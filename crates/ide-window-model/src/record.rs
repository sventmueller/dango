//! What a window shows as the next launch puts it back: its folder, its group of workspaces and its tabs.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// What a window shows, as the next launch puts it back.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowRecord {
    pub project: Option<PathBuf>,
    pub tabs: Vec<TabRecord>,
    /// The tab in front, as an index into `tabs`.
    pub selected: Option<usize>,
    /// The group of workspaces the window was one of, by its place among the groups (E202).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<usize>,
    /// The name the user gave the workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Whether it was the workspace of its group that showed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shown: bool,
    /// The machine of a remote workspace, whose read-only copy on this Mac `project` is (E207).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<ide_remote::Target>,
}

/// A tab that comes back at the next launch: the welcome tab, or an editor with its file, if it has one, and the name
/// of its copy against a crash, which exists while its text is unsaved.
pub use ide_restore::SavedDocument as TabRecord;

/// The record of a window whose tabs of the last run, `expected`, still come back: those, then what the window
/// `shows` beside its welcome page.
pub fn joined(expected: &WindowRecord, shows: WindowRecord) -> WindowRecord {
    let WindowRecord { tabs, selected, .. } = shows;
    let mut record = WindowRecord {
        tabs: expected.tabs.clone(),
        selected: expected.selected,
        ..shows
    };
    for (index, tab) in tabs.into_iter().enumerate() {
        if tab == TabRecord::Welcome {
            continue;
        }
        if selected == Some(index) {
            record.selected = Some(record.tabs.len());
        }
        record.tabs.push(tab);
    }
    record
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(path: &str) -> TabRecord {
        TabRecord::Editor {
            path: Some(path.into()),
            recovery: path.into(),
        }
    }

    fn untitled(recovery: &str) -> TabRecord {
        TabRecord::Editor {
            path: None,
            recovery: recovery.into(),
        }
    }

    fn record(tabs: Vec<TabRecord>, selected: Option<usize>) -> WindowRecord {
        WindowRecord {
            project: Some("/p".into()),
            tabs,
            selected,
            ..WindowRecord::default()
        }
    }

    #[test]
    fn tabs_that_still_come_back_stay_in_the_record() {
        let expected = record(vec![editor("a"), editor("b")], Some(1));
        let shows = record(vec![TabRecord::Welcome], Some(0));
        assert_eq!(joined(&expected, shows), expected);
    }

    #[test]
    fn what_the_user_opened_before_them_follows_and_keeps_its_place_in_front() {
        let expected = record(vec![editor("a")], Some(0));
        let shows = record(vec![TabRecord::Welcome, editor("new")], Some(1));
        assert_eq!(
            joined(&expected, shows),
            record(vec![editor("a"), editor("new")], Some(1))
        );
    }

    #[test]
    fn a_record_reads_back_as_written() {
        let records = vec![record(vec![TabRecord::Welcome, editor("a1"), untitled("b2")], Some(2))];
        let json = serde_json::to_value(&records).unwrap();
        assert_eq!(json[0]["tabs"][1]["kind"], "editor");
        assert_eq!(serde_json::from_value::<Vec<WindowRecord>>(json).unwrap(), records);
    }

    #[test]
    fn a_workspace_keeps_its_group_name_and_place_and_an_old_record_reads_without_them() {
        let workspace = WindowRecord {
            project: Some(PathBuf::from("/p/a")),
            group: Some(1),
            name: Some("Kunde".into()),
            shown: true,
            ..WindowRecord::default()
        };
        let text = serde_json::to_string(&workspace).unwrap();
        assert_eq!(serde_json::from_str::<WindowRecord>(&text).unwrap(), workspace);
        let old: WindowRecord = serde_json::from_str(r#"{"project":"/p","tabs":[],"selected":null}"#).unwrap();
        assert_eq!(old, record(vec![], None));
    }
}
