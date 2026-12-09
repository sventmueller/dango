//! What a Mac publishes in the shared CloudKit container, and the app's view of every Mac's publication.

use serde::{Deserialize, Serialize};

use crate::{Session, Source, Workspace};

/// The record type of a Mac's publication; one record per Mac.
pub const RECORD_TYPE: &str = "Mac";
/// The field holding the [`Snapshot`] as JSON.
pub const FIELD: &str = "snapshot";

/// The workspaces open on one Mac and their sessions at one moment; workspace ids are unique across Macs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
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

/// The snapshots of every Mac, read as one source.
#[derive(Debug, Clone, Default)]
pub struct Snapshots(pub Vec<Snapshot>);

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
        let snapshot = Snapshot { workspaces, sessions };
        let read = Snapshot::from_json(&snapshot.to_json());
        assert_eq!(read.as_ref(), Some(&snapshot));
        let all = Snapshots(vec![snapshot]);
        assert_eq!(all.workspaces(), Demo.workspaces());
        assert_eq!(all.sessions("app"), Demo.sessions("app"));
        assert!(Snapshot::from_json("{").is_none());
    }
}
