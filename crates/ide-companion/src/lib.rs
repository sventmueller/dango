//! What the companion app shows of the workspaces open on the user's Macs and the sessions in them: terminals, agent
//! threads and Software Factory orders. Each Mac publishes a [`Snapshot`] of its own, the app reads them all as
//! [`Snapshots`] through the [`Source`] the screens use; [`Demo`] stands in for pictures and tests.

#![forbid(unsafe_code)]

mod demo;
mod snapshot;

pub use demo::Demo;
use serde::{Deserialize, Serialize};
pub use snapshot::{FIELD, RECORD_TYPE, Snapshot, Snapshots};

/// A workspace open on one of the user's Macs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    /// What the Mac knows it by.
    pub id: String,
    /// The name the sidebar shows.
    pub name: String,
    /// Its folder, as the Mac shows it.
    pub path: String,
    /// The name of the Mac it is open on.
    pub mac: String,
    /// The server it runs on, for a workspace on another machine.
    pub remote: Option<String>,
}

/// What a session is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    /// A terminal tab.
    Terminal,
    /// An agent thread.
    Agent,
    /// A Software Factory order.
    Order,
}

impl Kind {
    /// Every kind, in the order the app lists them.
    pub const ALL: [Kind; 3] = [Kind::Terminal, Kind::Agent, Kind::Order];
}

/// Where a session stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    /// It works: a command runs, an agent answers, an order is being done.
    Running,
    /// It waits for the user, such as an agent asking for approval.
    Waiting,
    /// Nothing runs.
    Idle,
    /// It ended with an error.
    Failed,
}

/// A session of a workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// What the Mac knows it by.
    pub id: String,
    /// The workspace it belongs to.
    pub workspace: String,
    /// What it is.
    pub kind: Kind,
    /// Its tab's title.
    pub title: String,
    /// One line about it: a terminal's command, an agent's last step, an order's stage.
    pub detail: String,
    /// Where it stands.
    pub status: Status,
    /// The agent's id for an agent thread or order, such as `claude` or `codex`.
    pub agent: Option<String>,
}

/// Where the app reads the workspaces and sessions from.
pub trait Source {
    /// Every workspace, those of one Mac together.
    fn workspaces(&self) -> Vec<Workspace>;
    /// The sessions of workspace `id`.
    fn sessions(&self, workspace: &str) -> Vec<Session>;
}

/// The sessions of `sessions` grouped by kind in the order of [`Kind::ALL`], leaving out kinds without one.
pub fn sections(sessions: &[Session]) -> Vec<(Kind, Vec<Session>)> {
    Kind::ALL
        .into_iter()
        .map(|kind| {
            (
                kind,
                sessions.iter().filter(|s| s.kind == kind).cloned().collect::<Vec<_>>(),
            )
        })
        .filter(|(_, sessions)| !sessions.is_empty())
        .collect()
}

/// The workspaces of `workspaces` grouped by the Mac they are open on, in the order the Macs first appear.
pub fn macs(workspaces: &[Workspace]) -> Vec<(String, Vec<Workspace>)> {
    let mut out: Vec<(String, Vec<Workspace>)> = Vec::new();
    for workspace in workspaces {
        match out.iter_mut().find(|(mac, _)| *mac == workspace.mac) {
            Some((_, group)) => group.push(workspace.clone()),
            None => out.push((workspace.mac.clone(), vec![workspace.clone()])),
        }
    }
    out
}

/// The colour of agent `id` as red, green and blue, matching its tabs on the Mac.
pub fn agent_colour(id: &str) -> Option<(u8, u8, u8)> {
    match id {
        "claude" | "claude-acp" => Some((0xD9, 0x77, 0x57)),
        "codex" | "codex-acp" => Some((0x1F, 0x6F, 0xEB)),
        "opencode" => Some((0x3A, 0x3A, 0x3C)),
        "gemini" | "antigravity-acp" | "agy" => Some((0x42, 0x85, 0xF4)),
        _ => None,
    }
}

/// How many sessions of `sessions` wait for the user.
pub fn waiting(sessions: &[Session]) -> usize {
    sessions.iter().filter(|s| s.status == Status::Waiting).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str, kind: Kind, status: Status) -> Session {
        Session {
            id: id.into(),
            workspace: "w".into(),
            kind,
            title: id.into(),
            detail: String::new(),
            status,
            agent: None,
        }
    }

    #[test]
    fn sections_follow_the_kinds_order_and_skip_empty_ones() {
        let sessions = [
            session("a", Kind::Agent, Status::Running),
            session("t", Kind::Terminal, Status::Idle),
            session("t2", Kind::Terminal, Status::Waiting),
        ];
        let sections = sections(&sessions);
        let kinds: Vec<Kind> = sections.iter().map(|(kind, _)| *kind).collect();
        assert_eq!(kinds, [Kind::Terminal, Kind::Agent]);
        assert_eq!(sections[0].1.len(), 2);
        assert_eq!(waiting(&sessions), 1);
    }

    #[test]
    fn workspaces_group_by_mac_in_their_order() {
        let groups = macs(&Demo.workspaces());
        let names: Vec<&str> = groups.iter().map(|(mac, _)| mac.as_str()).collect();
        assert_eq!(names, ["MacBook Pro", "Mac Studio"]);
        assert_eq!(groups[0].1.len(), 2);
        assert_eq!(agent_colour("claude"), Some((0xD9, 0x77, 0x57)));
        assert_eq!(agent_colour("unknown"), None);
    }

    #[test]
    fn the_demo_has_a_workspace_with_every_kind_of_session() {
        let demo = Demo;
        let workspaces = demo.workspaces();
        assert!(!workspaces.is_empty());
        let every = workspaces
            .iter()
            .any(|w| sections(&demo.sessions(&w.id)).len() == Kind::ALL.len());
        assert!(every);
        assert!(demo.sessions("missing").is_empty());
    }
}
