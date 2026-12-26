//! Machines, workspaces and sessions for the tests of the first screen.

use ide_companion::{Demo, Kind, Publication, Session, Snapshot, Snapshots, Source, Status, Workspace};

/// The trusted workspace `id` of the machine it is put into.
pub(crate) fn workspace(id: &str) -> Workspace {
    Workspace {
        id: id.into(),
        name: id.into(),
        ci: None,
        ..Demo.workspaces().remove(0)
    }
}

/// The agent session `id` of `workspace`.
pub(crate) fn session(workspace: &str, id: &str, status: Status) -> Session {
    Session {
        id: id.into(),
        workspace: workspace.into(),
        kind: Kind::Agent,
        title: id.into(),
        detail: String::new(),
        status,
        agent: Some("claude".into()),
        finished: 0,
        thread: None,
        command: None,
        tab: None,
    }
}

/// The Mac whose ids start with `prefix`, as it reported at `modified`.
pub(crate) fn machine(prefix: &str, modified: f64, workspaces: Vec<Workspace>, sessions: Vec<Session>) -> Publication {
    Publication {
        record: format!("mac-{prefix}"),
        modified,
        snapshot: Snapshot {
            mac: prefix.into(),
            prefix: prefix.into(),
            workspaces,
            sessions,
            ..Snapshot::default()
        },
    }
}

/// What the list shows of `machines`, all just read.
pub(crate) fn shown(machines: &[Publication]) -> Snapshots {
    let now = machines.iter().map(|machine| machine.modified).fold(0.0, f64::max);
    Snapshots::active(machines, now, "")
}
