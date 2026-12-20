use serde::{Deserialize, Serialize};

use crate::capability::{DEVICES, FEED, SESSIONS, TABS, TERMINALS, WORKSPACES};
use crate::{ClientInfo, Content, TerminalFront};

/// What the server reports on its own, as the `method` and the `params` of a notification; a client skips what it does
/// not know.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum Event {
    /// The connected clients changed.
    #[serde(rename = "server/clients")]
    Clients { clients: Vec<ClientInfo> },
    /// The server is about to end; a client reconnects to the next instance.
    #[serde(rename = "server/ending")]
    Ending,

    /// The list of terminals changed and is now at this revision. This and the news of sessions and of devices come once
    /// until a client asks for the list again, however often it changes meanwhile.
    #[serde(rename = "terminal/changed")]
    TerminalsChanged { revision: u64 },
    /// A terminal's program ended, with its exit code when it exited normally.
    #[serde(rename = "terminal/ended")]
    TerminalEnded {
        #[serde(rename = "terminal")]
        id: u64,
        code: Option<i32>,
    },
    /// What runs in front in a terminal changed, or whether it reads a password; also once for every terminal when a
    /// client finished its handshake.
    #[serde(rename = "terminal/front")]
    TerminalFront {
        #[serde(rename = "terminal")]
        id: u64,
        front: TerminalFront,
        password: bool,
        /// The process number of the terminal's program on the server's machine.
        pid: u32,
    },

    /// The list of sessions changed and is now at this revision; what a session's agent reports changes it not.
    #[serde(rename = "session/changed")]
    SessionsChanged { revision: u64 },
    /// A session took in what its agent reported, so its feeds have a batch waiting.
    #[serde(rename = "feed/fed")]
    SessionFed {
        #[serde(rename = "session")]
        id: u64,
    },

    /// The tabs of workspace `workspace` changed and are now at this revision.
    #[serde(rename = "tab/changed")]
    TabsChanged { workspace: String, revision: u64 },

    /// The list of workspaces changed and is now at this revision.
    #[serde(rename = "workspace/changed")]
    WorkspacesChanged { revision: u64 },

    /// The list of paired devices changed and is now at this revision; a paired device, which cannot ask for the list,
    /// is not told.
    #[serde(rename = "device/changed")]
    DevicesChanged { revision: u64 },

    /// What the add-on `addon` reports: an enum tagged by `method` with its `params`, whose method follows the add-on's
    /// name on the wire. What it asks is a [`crate::Call::Addon`] of the server.
    #[serde(skip)]
    Addon { addon: String, event: Content },
    /// An event this build cannot read, by its name.
    #[serde(skip)]
    Unknown(String),
}

impl Event {
    /// What a client must be able to do to get the event, which is the subject it belongs to; `None` for what every
    /// client gets.
    pub fn needs(&self) -> Option<&str> {
        match self {
            Event::Clients { .. } | Event::Ending | Event::Unknown(_) => None,
            Event::TerminalsChanged { .. } | Event::TerminalEnded { .. } | Event::TerminalFront { .. } => {
                Some(TERMINALS)
            }
            Event::SessionsChanged { .. } => Some(SESSIONS),
            Event::SessionFed { .. } => Some(FEED),
            Event::DevicesChanged { .. } => Some(DEVICES),
            Event::TabsChanged { .. } => Some(TABS),
            Event::WorkspacesChanged { .. } => Some(WORKSPACES),
            Event::Addon { addon, .. } => Some(addon),
        }
    }
}
