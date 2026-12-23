use serde::ser::SerializeMap;
use serde::{Deserialize, Serialize, Serializer};

use crate::{Content, OpenedTerminal, Refusal, Status, TerminalList, Welcome};

/// What a call is answered with. On the wire it is the bare `result`, or the `error` of a refusal, and the call tells
/// which reply a result is ([`crate::Call::expects`]); the server keeps it on its disk tagged by `stored_reply`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kept", content = "with", rename_all = "snake_case")]
pub enum Reply {
    /// The call was carried out and has nothing to say.
    Done,
    /// The call was refused; its code tells one the server could not read or does not know from the others.
    Refused(Refusal),

    /// The handshake succeeded.
    Welcome(Welcome),
    /// The answer to [`crate::Call::Ping`], with the server's instance, which changes with every start.
    Pong { instance: String },
    /// The answer to [`crate::Call::Status`].
    Status(Status),

    /// The answer to [`crate::Call::Terminals`].
    Terminals(TerminalList),
    /// The answer to [`crate::Call::Attach`], the last message before the connection carries the terminal's output: the
    /// protocol both sides use, which no handshake agreed on before.
    Attached { protocol: u32 },
    /// The terminal [`crate::Call::OpenTerminal`] started.
    Terminal(OpenedTerminal),

    /// The answer to [`crate::Call::SessionList`].
    SessionList(SessionList),
    /// The server's number of the session [`crate::Call::StartSession`] started.
    Started { session: u64 },
    /// What a session or an add-on answered, `None` where an add-on has no answer.
    Answer(Option<Content>),
    /// What a session answered, as the result on the wire ([`crate::session::Verb::told`]).
    #[serde(skip)]
    Fields(Content),

    /// The answer to [`crate::Call::Tabs`].
    Tabs(Vec<crate::TabList>),
    /// The tab a call opened, started, found or registered.
    Tab(crate::TabEntry),

    /// The answer to [`crate::Call::Workspaces`].
    Workspaces(crate::WorkspaceList),
    /// The workspace [`crate::Call::CreateWorkspace`] made or found.
    Workspace(crate::WorkspaceEntry),
    /// The answer to [`crate::Call::BrowseFolders`].
    Folders(crate::FolderList),

    /// The answer to [`crate::Call::Devices`].
    Devices(crate::DeviceList),
    /// The answer to [`crate::Call::PairingCode`].
    PairingCode(crate::PairingCode),
    /// The answer to [`crate::Call::EnrollDevice`].
    Enrolled(crate::EnrolledDevice),
    /// The answer to [`crate::Call::Network`] and [`crate::Call::SetNetwork`].
    Network(crate::NetworkState),
}

impl Reply {
    /// A refusal for `reason` alone, in the user's words.
    pub fn refused(reason: impl Into<String>) -> Reply {
        Reply::Refused(Refusal::from(reason.into()))
    }

    /// A refusal of the code `code`.
    pub fn refused_as(code: &str, reason: impl Into<String>) -> Reply {
        Reply::Refused(Refusal::coded(code, reason))
    }

    /// Whether it is a refusal of the code `code`.
    pub fn is_refused_as(&self, code: &str) -> bool {
        matches!(self, Reply::Refused(why) if why.is(code))
    }
}

/// A reply as the `result` of a JSON-RPC response: always an object, so a field can join it.
pub(crate) struct Outcome<'a>(pub(crate) &'a Reply);

impl Serialize for Outcome<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        fn one<S: Serializer>(serializer: S, name: &str, value: &impl Serialize) -> Result<S::Ok, S::Error> {
            let mut map = serializer.serialize_map(Some(1))?;
            map.serialize_entry(name, value)?;
            map.end()
        }
        match self.0 {
            // A refusal stands under `error`.
            Reply::Done | Reply::Answer(None) | Reply::Refused(_) => serializer.serialize_map(Some(0))?.end(),
            Reply::Welcome(welcome) => welcome.serialize(serializer),
            Reply::Pong { instance } => one(serializer, "instance", instance),
            Reply::Status(status) => status.serialize(serializer),
            Reply::Terminals(list) => list.serialize(serializer),
            Reply::Attached { protocol } => one(serializer, "protocol", protocol),
            Reply::Terminal(opened) => opened.serialize(serializer),
            Reply::SessionList(list) => list.serialize(serializer),
            Reply::Started { session } => one(serializer, "session", session),
            Reply::Answer(Some(answer)) => one(serializer, "answer", answer),
            Reply::Fields(fields) => fields.serialize(serializer),
            Reply::Tabs(lists) => one(serializer, "workspaces", lists),
            Reply::Tab(tab) => tab.serialize(serializer),
            Reply::Workspaces(list) => list.serialize(serializer),
            Reply::Workspace(workspace) => workspace.serialize(serializer),
            Reply::Folders(folders) => folders.serialize(serializer),
            Reply::Devices(list) => list.serialize(serializer),
            Reply::PairingCode(code) => code.serialize(serializer),
            Reply::Enrolled(device) => device.serialize(serializer),
            Reply::Network(state) => state.serialize(serializer),
        }
    }
}

/// Every session a server runs, at the revision that rises with every change of the list, not of a session's content.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionList {
    pub revision: u64,
    pub sessions: Vec<SessionEntry>,
}

/// One session in [`Reply::SessionList`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionEntry {
    #[serde(rename = "session")]
    pub id: u64,
    /// The agent's id of the conversation, which a tab coming back looks for.
    #[serde(rename = "conversation")]
    pub resume: Option<String>,
    /// What the conversation is called; none before its agent or the user named it.
    #[serde(default)]
    pub title: Option<String>,
    /// Whether the agent was released while idle; a call to the session starts it again.
    pub parked: bool,
}
