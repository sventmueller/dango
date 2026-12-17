//! The agent and terminal tabs of a server's workspaces, which the server keeps and every client shows (docs/phase-30.md,
//! E436–E438, E443): a client lists them, opens and closes them through the server, names and orders them, and
//! registers those it opened without the server.

use serde::{Deserialize, Serialize};

use crate::TerminalSpec;

/// The first protocol that knows the calls of this module and [`crate::Event::TabsChanged`]; a Mac client below it
/// reports its tabs as before (E443).
pub const TABS_PROTOCOL: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TabKind {
    Agent,
    Terminal,
}

/// One tab as the server keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabEntry {
    /// Given by the server when the tab was opened or registered, never reused.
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
    /// Whether the workspace's folder is trusted; nothing starts in a tab of an untrusted one (E22, E441).
    pub trusted: bool,
    /// The key of the call that opened it, [`NewTab::key`] or the iPhone's command id, so a client whose open went
    /// unanswered finds its tab rather than opening another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

impl TabEntry {
    /// Whether its session or terminal runs on the server now; one that does not starts with [`crate::Call::StartTab`].
    pub fn runs(&self) -> bool {
        self.session.is_some() || self.terminal.is_some()
    }
}

/// The tabs of one workspace in the user's order, at the revision that rises with every change of them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabList {
    /// The workspace's id on the server.
    pub workspace: String,
    pub revision: u64,
    pub tabs: Vec<TabEntry>,
    /// A client older than [`TABS_PROTOCOL`] reports this workspace's tabs; what it shows beyond this list stays its
    /// own, and the iPhone sees each tab once (E443).
    #[serde(default)]
    pub reported: bool,
    /// The generation of the server's kept state: the same over a restart, new once the state had to start anew or
    /// from its backup, when a client registers its tabs again instead of closing those the list lacks.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub epoch: String,
}

/// What [`crate::Call::OpenTab`] opens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewTab {
    /// The client's id of the call, made before the first try: a repeat opens no second tab but gets the first one's
    /// answer.
    pub key: String,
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

/// What a new tab runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Opening {
    /// A session of `agent`, started from the client's `ide_session::PortableLaunch` in JSON text, or as the server
    /// starts one for the iPhone when `None`.
    Agent {
        agent: String,
        #[serde(default)]
        launch: Option<String>,
    },
    /// A terminal as `spec` says, the server's login shell in the workspace's folder when `None`.
    Terminal {
        #[serde(default)]
        spec: Option<TerminalSpec>,
    },
}

/// A tab a client opened without the server, which [`crate::Call::RegisterTab`] puts on the list; one the server has
/// already, by its session, terminal or conversation, is not added twice (R162).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    /// The `ide_session::PortableLaunch` in JSON text the server starts the session again with after a restart.
    #[serde(default)]
    pub launch: Option<String>,
    /// The key of an [`crate::Call::OpenTab`] whose answer did not come: the tab opened under it is the one meant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}
