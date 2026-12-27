//! The agent and terminal tabs of a server's workspaces, which the server keeps and every client shows (docs/phase-30.md,
//! E436–E438): a client lists them, opens and closes them through the server, names and orders them, and
//! registers those it opened without the server.

use ide_base::unknown::{Unknown, keeps_unknown};
use serde::{Deserialize, Serialize};

use crate::{Content, TerminalSpec};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum TabKind {
    Agent,
    Terminal,
    /// A kind this build does not know, whose tab it leaves alone.
    #[serde(skip)]
    Unknown(Unknown),
}

keeps_unknown!(TabKind);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabEntry {
    /// Given by the server when the tab was opened or registered, never reused.
    #[serde(rename = "tab", alias = "id")]
    pub id: String,
    pub kind: TabKind,
    pub title: String,
    /// The agent of an agent tab, such as `claude`.
    #[serde(default)]
    pub agent: Option<String>,
    /// The agent's id of the conversation, once the agent named it; a tab without a session resumes it.
    #[serde(default)]
    pub conversation: Option<String>,
    /// The server's number of the agent session while it runs.
    #[serde(default)]
    pub session: Option<u64>,
    /// The server's id of the terminal while its program runs.
    #[serde(default)]
    pub terminal: Option<u64>,
    /// Whether the workspace's folder is trusted; nothing starts in a tab of an untrusted one.
    pub trusted: bool,
    /// The id of the call that opened it, [`NewTab::once`] or the iPhone's command id, so a client whose open went
    /// unanswered finds its tab rather than opening another.
    #[serde(default, alias = "key", skip_serializing_if = "Option::is_none")]
    pub once: Option<String>,
    /// Whether another agent opened it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub led: bool,
}

impl TabEntry {
    /// Whether its session or terminal runs on the server now; one that does not starts with [`crate::Call::StartTab`].
    pub fn runs(&self) -> bool {
        self.session.is_some() || self.terminal.is_some()
    }
}

/// The tabs of one workspace in the user's order, at the revision that rises with every change of them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TabList {
    /// The workspace's id on the server.
    pub workspace: String,
    pub revision: u64,
    pub tabs: Vec<TabEntry>,
    /// The generation of the server's kept state: the same over a restart, new once the state had to start anew or
    /// from its backup, when a client registers its tabs again instead of closing those the list lacks.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub epoch: String,
}

/// What [`crate::Call::OpenTab`] opens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewTab {
    /// The client's id of the call, made before the first try: a repeat opens no second tab but gets the first one's
    /// answer.
    pub once: String,
    /// The workspace's id on the server.
    pub workspace: String,
    pub opening: Opening,
    /// The agent's or the shell's name when `None`.
    #[serde(default)]
    pub title: Option<String>,
    /// Its place among the workspace's tabs, the end when `None`.
    #[serde(default)]
    pub at: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Opening {
    /// A session of `agent`, started from the client's `ide_session::PortableLaunch`, or as the server
    /// starts one for the iPhone when `None`.
    Agent {
        agent: String,
        #[serde(default)]
        launch: Option<Content>,
    },
    /// A terminal as `spec` says, the server's login shell in the workspace's folder when `None`.
    Terminal {
        #[serde(default)]
        spec: Option<TerminalSpec>,
    },
}

/// A tab a client opened without the server, which [`crate::Call::RegisterTab`] puts on the list; one the server has
/// already, by its session, terminal or conversation, is not added twice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KnownTab {
    pub workspace: String,
    pub kind: TabKind,
    pub title: String,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub conversation: Option<String>,
    /// The server's number of the session the tab follows, if it runs on the server.
    #[serde(default)]
    pub session: Option<u64>,
    /// The server's id of the terminal the tab shows, if it runs on the server.
    #[serde(default)]
    pub terminal: Option<u64>,
    /// The `ide_session::PortableLaunch` the server starts the session again with after a restart.
    #[serde(default)]
    pub launch: Option<Content>,
    /// The `once` of a [`crate::Call::OpenTab`] whose answer did not come: the tab opened under it is the one meant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opened_once: Option<String>,
}
