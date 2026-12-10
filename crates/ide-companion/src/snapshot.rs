//! What a Mac publishes in the shared CloudKit container, and the app's view of every Mac's publication.

use serde::{Deserialize, Serialize};

use crate::{Session, Source, Workspace};

/// The record type of a Mac's publication; one record per running instance.
pub const RECORD_TYPE: &str = "Mac";
/// The field holding the [`Snapshot`] as JSON.
pub const FIELD: &str = "snapshot";

/// The workspaces open on one Mac and their sessions at one moment; workspace ids are unique across Macs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    /// The computer's name, also available when it has no workspaces open.
    #[serde(default)]
    pub mac: String,
    /// The app that wrote it, so that two apps on one Mac are told apart; empty in older snapshots.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub app: String,
    /// The workspaces in the order the Mac's sidebar lists them.
    pub workspaces: Vec<Workspace>,
    /// The sessions of all of them.
    pub sessions: Vec<Session>,
}

impl Snapshot {
    /// The snapshot as the record's field holds it.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// The snapshot a record's field holds, `None` for one this version cannot read.
    pub fn from_json(text: &str) -> Option<Snapshot> {
        serde_json::from_str(text).ok()
    }
}

/// A stored snapshot with the CloudKit server's modification time.
pub struct Publication {
    /// The instance's record name, used to order instances with the same computer name.
    pub record: String,
    /// When it last reported to CloudKit, in seconds since 1970.
    pub modified: f64,
    /// The published workspaces and sessions.
    pub snapshot: Snapshot,
}

impl Publication {
    /// Whether this instance has reported to CloudKit in the last three minutes.
    pub fn is_active(&self, now: f64) -> bool {
        now - self.modified < 180.0
    }

    /// The computer's name, followed by the app's when another app than `own` wrote the snapshot.
    fn label(&self, own: &str) -> String {
        let app = &self.snapshot.app;
        if app.is_empty() || app == own {
            self.mac().to_owned()
        } else {
            format!("{} · {app}", self.mac())
        }
    }

    fn mac(&self) -> &str {
        if !self.snapshot.mac.is_empty() {
            return &self.snapshot.mac;
        }
        // Older snapshots only included the computer name on each workspace.
        self.snapshot
            .workspaces
            .first()
            .map(|w| w.mac.as_str())
            .filter(|name| !name.is_empty())
            .unwrap_or("Mac")
    }
}

/// The active snapshots, read as one source.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshots(Vec<Snapshot>);

impl Snapshots {
    /// Builds the visible list, with one section per instance and numbered names where names coincide; an instance of
    /// another app than `own` carries that app's name beside the computer's.
    pub fn active(records: &[Publication], now: f64, own: &str) -> Self {
        let mut active: Vec<_> = records
            .iter()
            .filter(|record| record.is_active(now))
            .map(|record| (record.label(own), record))
            .collect();
        active.sort_by(|(a, x), (b, y)| (a, &x.record).cmp(&(b, &y.record)));
        let mut snapshots = Vec::with_capacity(active.len());
        for group in active.chunk_by(|(a, _), (b, _)| a == b) {
            for (index, (name, record)) in group.iter().enumerate() {
                let mut snapshot = record.snapshot.clone();
                snapshot.mac = if group.len() == 1 {
                    name.to_owned()
                } else {
                    format!("{name} ({})", index + 1)
                };
                for workspace in &mut snapshot.workspaces {
                    workspace.mac.clone_from(&snapshot.mac);
                }
                snapshots.push(snapshot);
            }
        }
        Self(snapshots)
    }

    /// The named sections shown in the companion, each with its instance's workspaces.
    pub fn groups(&self) -> Vec<(String, Vec<Workspace>)> {
        self.0.iter().map(|s| (s.mac.clone(), s.workspaces.clone())).collect()
    }
}

impl Source for Snapshots {
    fn workspaces(&self) -> Vec<Workspace> {
        self.0.iter().flat_map(|s| s.workspaces.iter().cloned()).collect()
    }

    fn sessions(&self, workspace: &str) -> Vec<Session> {
        self.0
            .iter()
            .flat_map(|s| s.sessions.iter())
            .filter(|s| s.workspace == workspace)
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Demo;

    #[test]
    fn a_snapshot_survives_its_record_and_feeds_the_app() {
        let workspaces = Demo.workspaces();
        let sessions = workspaces.iter().flat_map(|w| Demo.sessions(&w.id)).collect();
        let snapshot = Snapshot {
            workspaces,
            sessions,
            ..Snapshot::default()
        };
        let read = Snapshot::from_json(&snapshot.to_json());
        assert_eq!(read.as_ref(), Some(&snapshot));
        let all = Snapshots(vec![snapshot]);
        assert_eq!(all.workspaces(), Demo.workspaces());
        assert_eq!(all.sessions("app"), Demo.sessions("app"));
        assert!(Snapshot::from_json("{").is_none());
    }

    #[test]
    fn same_name_instances_have_separate_sections_until_their_own_snapshot_expires() {
        let publication = |record: &str, name: &str, modified| Publication {
            record: record.to_owned(),
            modified,
            snapshot: Snapshot {
                mac: name.to_owned(),
                workspaces: Demo
                    .workspaces()
                    .into_iter()
                    .take(1)
                    .map(|mut workspace| {
                        workspace.id = format!("{record}-1");
                        workspace
                    })
                    .collect(),
                ..Snapshot::default()
            },
        };
        let records = [
            publication("debug", "Mac", 100.0),
            publication("studio", "Studio", 245.0),
            publication("app", "Mac", 250.0),
        ];
        let visible = Snapshots::active(&records, 279.0, "");
        let workspaces = visible.workspaces();
        assert_eq!(
            workspaces
                .iter()
                .map(|w| (w.id.as_str(), w.mac.as_str()))
                .collect::<Vec<_>>(),
            [("app-1", "Mac (1)"), ("debug-1", "Mac (2)"), ("studio-1", "Studio")]
        );

        let groups = Snapshots::active(&records, 280.0, "").groups();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].0, "Mac");
        assert_eq!(groups[0].1[0].id, "app-1");
    }

    #[test]
    fn an_active_instance_can_have_an_empty_section_and_older_records_still_have_a_name() {
        let records = [
            Publication {
                record: "empty".into(),
                modified: 90.0,
                snapshot: Snapshot {
                    mac: "Empty".into(),
                    ..Snapshot::default()
                },
            },
            Publication {
                record: "legacy".into(),
                modified: 90.0,
                snapshot: Snapshot::from_json(
                    r#"{"workspaces":[{"id":"a-1","name":"App","path":"~/app","mac":"Old"}],"sessions":[]}"#,
                )
                .expect("older snapshots still decode"),
            },
        ];
        let groups = Snapshots::active(&records, 100.0, "").groups();
        assert_eq!(groups[0], ("Empty".into(), Vec::new()));
        assert_eq!(groups[1].0, "Old");
    }

    #[test]
    fn another_apps_instance_on_the_same_mac_carries_its_name() {
        let publication = |record: &str, app: &str| Publication {
            record: record.to_owned(),
            modified: 90.0,
            snapshot: Snapshot {
                mac: "Mac".into(),
                app: app.into(),
                ..Snapshot::default()
            },
        };
        let records = [
            publication("own", "Own"),
            publication("other", "Other"),
            publication("old", ""),
        ];
        let names: Vec<String> = Snapshots::active(&records, 100.0, "Own")
            .groups()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, ["Mac (1)", "Mac (2)", "Mac · Other"]);
    }
}
