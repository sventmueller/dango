//! What a Mac client tells its Dango server about the windows it has open, and what the server says back
//! (docs/phase-22.md, stage 5): the server keeps the workspaces and their tabs when the app is gone, builds the
//! iPhone's snapshot from them, hands a client what only it can carry out, and has it open what was started while no
//! client was there.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{AgentOffer, CiSummary, Detail, GitSummary, Kind, Outcome, Status};

/// The workspaces of a Mac client's windows, in the sidebar's order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub workspaces: Vec<ReportedWorkspace>,
    /// The user lets the iPhone see this Mac, which the server's iCloud bridge follows.
    #[serde(default)]
    pub companion: bool,
    /// The agent accounts the iPhone switches, their target under the client's own ids (E238).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accounts: Option<crate::Accounts>,
}

/// One workspace of a Mac client.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportedWorkspace {
    /// The id the client knows it by, which the server names when it hands a command on.
    pub client: String,
    /// The id of the workspace on the server the client reports to, `None` for a remote workspace of another server
    /// (docs/phase-25.md, E389).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    /// Its folder on this Mac; for a remote workspace, that of its copy.
    pub folder: PathBuf,
    /// The name the sidebar shows.
    pub name: String,
    /// Its folder as the sidebar shows it.
    pub path: String,
    /// The server it runs on, for a workspace on another machine.
    pub remote: Option<String>,
    pub trusted: bool,
    pub runs_untrusted: bool,
    pub orders: bool,
    pub agents: Vec<AgentOffer>,
    pub git: Option<GitSummary>,
    pub ci: Option<CiSummary>,
    /// For a remote workspace, the id its own server shows it to the iPhone by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub served: Option<String>,
    /// Its terminals, agent threads and orders, in the order of the tab bar.
    pub tabs: Vec<ReportedTab>,
    /// The files below its folder with changes an editor has not saved.
    pub unsaved: Vec<PathBuf>,
}

/// One tab of a reported workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportedTab {
    /// The session id the client knows it by.
    pub client: String,
    pub kind: Kind,
    pub title: String,
    pub detail: String,
    pub status: Status,
    pub agent: Option<String>,
    pub finished: u64,
    pub backing: Backing,
    /// The id of an agent tab's thread, which the server's session for it shares before the agent named it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    /// The permission modes an agent tab offers, which only the tab knows in full (Plan+, E397).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modes: Vec<crate::ModeChoice>,
    /// The id of the iPhone's command that opened the tab's session, while the client still keeps it (E417).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The server's id of the tab, from a client that opened or registered it there (docs/phase-30.md, E436).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Backing {
    /// A terminal of the server, by its id there.
    Terminal(u64),
    /// An agent session whose agent knows it by this id, which the server looks for among its sessions.
    Agent(String),
    /// Something only the client has, such as a remote workspace's terminal or an order.
    Client,
}

/// What a Mac client opens as a tab: a session or a terminal the server started while no client was connected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Adopt {
    /// An agent session, which the client's tab joins by the agent's id for it.
    Agent {
        folder: PathBuf,
        /// The agent, such as `claude`.
        agent: String,
        /// The agent's id of the session.
        session: String,
        title: String,
    },
    /// A terminal of the server, which the client's tab joins by its id.
    Terminal { folder: PathBuf, id: u64 },
}

/// What a Mac client answers to a command the server handed on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Forwarded {
    pub outcome: Outcome,
    /// The detail as JSON, for a fetch.
    pub detail: Option<String>,
    /// The file that goes with the detail as its asset, as a preview's does (E264).
    pub asset: Option<PathBuf>,
    /// As [`crate::Receipt::unclear`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unclear: bool,
}

impl Forwarded {
    /// A refusal with why in one sentence.
    pub fn refused(why: impl Into<String>) -> Forwarded {
        Forwarded {
            outcome: Outcome::Refused(why.into()),
            detail: None,
            asset: None,
            unclear: false,
        }
    }

    /// A refusal with why in one sentence that leaves open whether the command took effect.
    pub fn unclear(why: impl Into<String>) -> Forwarded {
        Forwarded {
            unclear: true,
            ..Forwarded::refused(why)
        }
    }
}

/// What a server answers to a command the iPhone sent it directly, the receipt and detail iCloud would bring.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answered {
    pub outcome: Outcome,
    pub detail: Option<Detail>,
    /// A preview's file in base64, which iCloud would bring as the detail's asset (E264).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    /// As [`crate::Receipt::unclear`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unclear: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_survives_the_round_trip() {
        let report = Report {
            workspaces: vec![ReportedWorkspace {
                client: "local-1.2".into(),
                folder: "/w/app".into(),
                name: "app".into(),
                path: "~/app".into(),
                tabs: vec![ReportedTab {
                    client: "local-1.2-3".into(),
                    kind: Kind::Agent,
                    title: "Fix".into(),
                    detail: String::new(),
                    status: Status::Running,
                    agent: Some("claude".into()),
                    finished: 2,
                    backing: Backing::Agent("abc".into()),
                    thread: Some("t1".into()),
                    modes: vec![crate::ModeChoice {
                        id: "planPlus".into(),
                        label: "Plan+".into(),
                        symbol: None,
                        section: 0,
                        checked: true,
                        enabled: true,
                    }],
                    command: Some("c-1".into()),
                    tab: Some("t-1".into()),
                }],
                unsaved: vec!["/w/app/src/main.rs".into()],
                ..ReportedWorkspace::default()
            }],
            companion: true,
            accounts: Some(crate::Accounts {
                target: "local-accounts".into(),
                agents: Vec::new(),
            }),
        };
        let json = crate::to_json(&report);
        assert_eq!(crate::from_json::<Report>(&json), Some(report));
        let adopt = Adopt::Terminal {
            folder: "/w".into(),
            id: 4,
        };
        assert_eq!(crate::from_json::<Adopt>(&crate::to_json(&adopt)), Some(adopt));
    }
}
