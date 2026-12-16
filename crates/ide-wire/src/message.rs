use serde::{Deserialize, Serialize};

/// The protocol this build speaks best.
pub const PROTOCOL: u32 = 2;

/// The oldest protocol this build still speaks, so that a client and a server of neighbouring versions agree after an
/// update until the server restarts (R120).
pub const OLDEST_PROTOCOL: u32 = 1;

/// The server numbers its agent sessions after this, so a client tells them from those of its own registry.
pub const SERVER_SESSIONS: u64 = 1 << 48;

/// One frame's content.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    /// A request the other side answers once with a [`Message::Reply`] of the same id.
    Call { id: i64, call: Call },
    /// The answer to the call `id`.
    Reply { id: i64, reply: Reply },
    /// Something the server reports on its own; `seq` rises by one per event of a connection.
    Event { seq: u64, event: Event },
}

impl Message {
    pub fn to_body(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// The message a frame body holds.
    pub fn from_body(body: &[u8]) -> serde_json::Result<Message> {
        serde_json::from_slice(body)
    }

    /// The whole frame, header included.
    pub fn to_frame(&self) -> Vec<u8> {
        ide_process::framing::frame(&self.to_body())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "call", content = "with", rename_all = "snake_case")]
pub enum Call {
    /// The first call of every connection; nothing else is answered before it.
    Hello(Hello),
    /// How the server is doing.
    Status,
    /// Ends the server once its running work is stopped.
    Shutdown,
    /// Ends the server and starts it again, as an update needs.
    Restart,
    /// Starts a terminal; answered with [`Reply::Terminal`].
    OpenTerminal(TerminalSpec),
    /// Turns this connection into the terminal's byte stream once [`Reply::Attached`] came: what the client writes
    /// is typed into the terminal, what the terminal writes comes back, starting with what it showed recently.
    Attach {
        id: u64,
        columns: u16,
        rows: u16,
    },
    Resize {
        id: u64,
        columns: u16,
        rows: u16,
    },
    Terminals,
    /// Ends the terminal's program.
    CloseTerminal {
        id: u64,
    },
    /// Starts an agent session from an `ide_session::PortableLaunch` as JSON text, which keeps the thread's maps
    /// readable; answered with [`Reply::Answer`] carrying the session's number or why it did not start.
    StartSession(String),
    /// Runs an `ide_session::Command` on the session; answered with [`Reply::Answer`] carrying its reply.
    Session {
        id: u64,
        command: String,
    },
    /// Runs an `ide_session::HandleCall` on the session's handle; answered with [`Reply::Answer`].
    SessionHandle {
        id: u64,
        call: String,
    },
    /// Ends the session and lets it go.
    EndSession {
        id: u64,
    },
    /// The sessions the server runs; answered with [`Reply::Sessions`].
    Sessions,
    /// The client's answer to the server's [`Event::Ask`] `id` as JSON text, `None` when it has none; answered with
    /// [`Reply::Done`].
    Answer {
        id: i64,
        answer: Option<String>,
    },
    /// Opens a pairing code for a device that pairs over the network; answered with [`Reply::PairingCode`].
    PairingCode,
    /// The devices paired over the network; answered with [`Reply::Devices`].
    Devices,
    /// Forgets a paired device, which can no longer connect.
    RevokeDevice {
        id: String,
    },
    /// The network listener's state; answered with [`Reply::Network`].
    Network,
    /// Changes the listener's settings; answered with [`Reply::Network`].
    SetNetwork(crate::NetworkSettings),
    /// Pairs the calling client itself, which reached the server through the local socket or the ssh bridge and is
    /// trusted by that; answered with [`Reply::Paired`].
    PairDevice {
        name: String,
    },
    /// What the server sees in place of a call a network connection may not make, named by `call`; refused.
    NotOverNetwork {
        call: String,
    },
    /// What a Mac client's windows show of the server's workspaces, as an `ide_companion::Report` in JSON text, which
    /// never changes the list (E389); answered with [`Reply::Companion`] carrying the `ide_companion::Adopt` list of
    /// what the client opens as tabs.
    ReportWorkspaces(String),
    /// The workspaces the server owns; answered with [`Reply::Workspaces`].
    Workspaces,
    /// Makes a workspace, or finds the one of the same folder; answered with [`Reply::Workspace`].
    CreateWorkspace(crate::NewWorkspace),
    /// Takes the workspace off the list, never its folder (E381). While work runs in it and `stop` is false, answered
    /// with [`Reply::Busy`]; with `stop` the work ends first.
    RemoveWorkspace {
        id: String,
        #[serde(default)]
        stop: bool,
    },
    /// Answered with [`Reply::Stale`] when the list moved past `revision`, the one the client saw.
    RenameWorkspace {
        id: String,
        name: String,
        revision: u64,
    },
    /// Puts the workspace at place `to` of the list; answered with [`Reply::Stale`] like [`Call::RenameWorkspace`].
    MoveWorkspace {
        id: String,
        to: usize,
        revision: u64,
    },
    /// Trusts the workspace's folder or takes the trust back (E22, E382), as the client asked the user.
    TrustWorkspace {
        id: String,
        trusted: bool,
    },
    /// The folders inside `folder`, the home folder when `None`, never outside it; answered with [`Reply::Folders`].
    BrowseFolders {
        #[serde(default)]
        folder: Option<std::path::PathBuf>,
    },
    /// The snapshot of this server the iPhone shows; answered with [`Reply::Companion`] carrying an
    /// `ide_companion::Snapshot`.
    CompanionSnapshot,
    /// The thread of agent session `session` as the iPhone reads it; answered with [`Reply::Companion`] carrying the
    /// thread record's JSON.
    CompanionThread {
        session: String,
    },
    /// Carries out an `ide_companion::Command` in JSON text, as the iPhone sends it over the network; answered with
    /// [`Reply::Companion`] carrying an `ide_companion::Answered`.
    CompanionCommand(String),
    /// Whether the server writes to iCloud for the iPhone; answered with [`Reply::Companion`] carrying the prefix of
    /// its ids, or `null`.
    CompanionBridge,
    /// Asks the Software Factory in the server an `ide_leitstand::wire::Call` in JSON text (stage 4); answered with
    /// [`Reply::Answer`] carrying the call's JSON value, `None` where the server runs no factory, as under Linux.
    Factory(String),
}

/// Whether a call may come over the server's network listener, where paired devices connect (E293, E321).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// Over the local socket, the ssh bridge and the network alike.
    Anywhere,
    /// Only over the local socket and the ssh bridge; over the network the server sees [`Call::NotOverNetwork`]
    /// carrying this name of the call instead.
    Local(&'static str),
}

impl Call {
    /// Where the call may come from; every variant states it, so a new one does not compile without a decision.
    pub fn reach(&self) -> Reach {
        match self {
            Call::Hello(_)
            | Call::Status
            | Call::Shutdown
            | Call::Restart
            | Call::OpenTerminal(_)
            // As the first call of a connection of its own the server attaches it before it screens network calls.
            | Call::Attach { .. }
            | Call::Resize { .. }
            | Call::Terminals
            | Call::CloseTerminal { .. }
            | Call::StartSession(_)
            | Call::Session { .. }
            | Call::SessionHandle { .. }
            | Call::EndSession { .. }
            | Call::Sessions
            | Call::Answer { .. }
            | Call::NotOverNetwork { .. }
            | Call::ReportWorkspaces(_)
            | Call::Workspaces
            | Call::CreateWorkspace(_)
            | Call::RemoveWorkspace { .. }
            | Call::RenameWorkspace { .. }
            | Call::MoveWorkspace { .. }
            | Call::TrustWorkspace { .. }
            | Call::BrowseFolders { .. }
            | Call::CompanionSnapshot
            | Call::CompanionThread { .. }
            | Call::CompanionCommand(_)
            | Call::CompanionBridge
            | Call::Factory(_) => Reach::Anywhere,
            Call::PairingCode | Call::PairDevice { .. } => Reach::Local("pairing"),
            Call::Devices => Reach::Local("the list of devices"),
            Call::RevokeDevice { .. } => Reach::Local("revoking a device"),
            Call::Network | Call::SetNetwork(_) => Reach::Local("the network settings"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "reply", content = "with", rename_all = "snake_case")]
pub enum Reply {
    /// The handshake succeeded.
    Welcome(Welcome),
    /// The answer to [`Call::Status`].
    Status(Status),
    /// The call was understood and carried out.
    Done,
    /// The call was refused, with the reason in the user's words.
    Refused { reason: String },
    /// The terminal [`Call::OpenTerminal`] started.
    Terminal {
        id: u64,
        /// The process number of the terminal's program on the server's machine; 0 from a server that does not say.
        #[serde(default)]
        pid: u32,
    },
    /// The connection carries the terminal's bytes from now on.
    Attached,
    /// The answer to [`Call::Terminals`].
    Terminals(Vec<TerminalInfo>),
    /// What a session answered, `None` once the server let it go.
    Answer(Option<String>),
    /// The answer to [`Call::Sessions`].
    Sessions(Vec<u64>),
    /// The answer to [`Call::PairingCode`].
    PairingCode(crate::PairingCode),
    /// The answer to [`Call::Devices`].
    Devices(Vec<crate::DeviceInfo>),
    /// The answer to [`Call::Network`] and [`Call::SetNetwork`].
    Network(crate::NetworkState),
    /// The answer to [`Call::PairDevice`].
    Paired(crate::DeviceCredentials),
    /// The JSON text that answers a call about the iPhone or the workspaces.
    Companion(String),
    /// The answer to [`Call::Workspaces`].
    Workspaces(crate::WorkspaceList),
    /// The workspace [`Call::CreateWorkspace`] made or found.
    Workspace(crate::WorkspaceEntry),
    /// What runs in a workspace [`Call::RemoveWorkspace`] would end, by name.
    Busy(Vec<String>),
    /// The list is at this revision, past the one a change named.
    Stale(u64),
    /// The answer to [`Call::BrowseFolders`].
    Folders(crate::FolderList),
}

/// What the server reports on its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", content = "with", rename_all = "snake_case")]
pub enum Event {
    /// The connected clients changed.
    Clients(Vec<ClientInfo>),
    /// The server is about to end; a client reconnects to the next instance.
    Ending,
    /// A terminal's program ended, with its exit code when it exited normally.
    TerminalEnded { id: u64, code: Option<i32> },
    /// What runs in front in a terminal changed, or whether it reads a password; also once for every terminal when a
    /// client finished its handshake.
    TerminalFront {
        id: u64,
        front: TerminalFront,
        password: bool,
        /// The process number of the terminal's program on the server's machine; 0 from a server that does not say.
        #[serde(default)]
        pid: u32,
    },
    /// A session took in what its agent reported, so its subscribers have a batch waiting.
    SessionFed { id: u64 },
    /// A question of the server to this client, which it answers with [`Call::Answer`] of the same id; without an
    /// answer in time the server takes its fallback (E291).
    Ask { id: i64, ask: Ask },
    /// A command of the iPhone only a Mac client can carry out, an `ide_companion::Action` in JSON text addressed with
    /// the client's ids; the client answers with [`Call::Answer`] of the same id carrying an `ide_companion::Forwarded`.
    CompanionAsk { id: i64, action: String },
    /// The server started a session or a terminal while no client was connected, which a client reports its windows
    /// for, to hear what it opens.
    TabsPending,
    /// The server's iCloud bridge started or stopped writing for the iPhone, sent to the Mac clients, which write
    /// themselves only while it does not.
    CompanionBridge(bool),
    /// An `ide_leitstand::wire::Event` of the Software Factory in the server, in JSON text.
    Factory(String),
    /// The list of workspaces changed and is now at this revision; only to clients of
    /// [`crate::WORKSPACES_PROTOCOL`] or later.
    WorkspacesChanged { revision: u64 },
    /// A question of the Software Factory to a Mac client, an `ide_leitstand::wire::Ask` in JSON text, for what the
    /// server never reads itself (R126); the client answers with [`Call::Answer`] of the same id.
    FactoryAsk { id: i64, ask: String },
}

impl Event {
    /// The oldest protocol whose clients know the event; an older client closes its connection on one it does not.
    pub fn protocol(&self) -> u32 {
        match self {
            Event::WorkspacesChanged { .. } => crate::WORKSPACES_PROTOCOL,
            _ => OLDEST_PROTOCOL,
        }
    }
}

/// What the server asks a Mac client, for what only the editor knows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ask {
    /// The language servers' diagnostics of the project at `root`, of `path` or of every file; answered with an
    /// `Option<Vec<ide_agent::Diagnostic>>`, `None` while no language server runs for the project.
    Diagnostics {
        root: std::path::PathBuf,
        path: Option<std::path::PathBuf>,
    },
}

/// The program in front in a terminal, as far as it matters to a client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalFront {
    /// A coding agent, by the name of its executable.
    Agent(String),
    /// A session on another machine, such as `ssh`.
    Remote(String),
    /// The shell waits for input.
    Shell(String),
    Other(String),
    Unknown,
}

/// What [`Call::OpenTerminal`] starts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalSpec {
    pub program: TerminalProgram,
    pub cwd: std::path::PathBuf,
    pub columns: u16,
    pub rows: u16,
    /// The program's environment, as the client's login shell has it; empty for the server's own login-shell environment.
    pub env: Vec<(String, String)>,
    /// Whether the server injects its shell integration, which it keeps beside itself.
    pub shell_integration: bool,
    pub ssh_integration: bool,
    pub scrollback: usize,
    /// A name the client gives it, so a client that lost its connection finds it again by name.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalProgram {
    /// The user's shell as a login shell.
    LoginShell(std::path::PathBuf),
    Command {
        program: std::path::PathBuf,
        args: Vec<String>,
    },
    /// `ssh` with its arguments.
    Ssh(Vec<String>),
}

/// One terminal the server holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalInfo {
    pub id: u64,
    pub cwd: std::path::PathBuf,
    pub title: String,
    /// The program in front, such as a coding agent, by its name.
    pub foreground: Option<String>,
    pub running: bool,
    #[serde(default)]
    pub name: Option<String>,
    /// The process number of the terminal's program on the server's machine; 0 from a server that does not say.
    #[serde(default)]
    pub pid: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientKind {
    /// The Mac app.
    Mac,
    /// The server's own command line, as `ide-server status` uses it.
    Cli,
    /// The ssh bridge of a client on another machine.
    Bridge,
    /// The iPhone app, connected over the network.
    Phone,
}

/// The client's side of the handshake.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    pub client: ClientKind,
    /// The client's version, for the status display.
    pub version: String,
    /// The oldest and the newest protocol the client speaks.
    pub protocols: (u32, u32),
}

impl Hello {
    /// The hello of a client of this build.
    pub fn new(client: ClientKind, version: &str) -> Hello {
        Hello {
            client,
            version: version.to_string(),
            protocols: (OLDEST_PROTOCOL, PROTOCOL),
        }
    }
}

/// The server's side of the handshake.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Welcome {
    /// Changes with every start of the server, so a client notices a restart behind a reconnect.
    pub instance: String,
    pub version: String,
    /// The protocol both sides use from now on.
    pub protocol: u32,
}

/// The answer to [`Call::Status`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub instance: String,
    pub version: String,
    pub pid: u32,
    /// Seconds since 1970 when the server started.
    pub started: u64,
    pub clients: Vec<ClientInfo>,
    /// Tells the server's executable from another build of the same version, as `ide_server::build_stamp` gives it.
    #[serde(default)]
    pub build: String,
    /// The server's iCloud, `None` where it may not use iCloud.
    #[serde(default)]
    pub icloud: Option<CloudInfo>,
    /// Why the server's Software Factory stays off, in the user's words.
    #[serde(default)]
    pub factory_off: Option<String>,
    /// The work a restart would end, by name: busy agents, agents in front in terminals and running orders; `None` from
    /// a server too old to say.
    #[serde(default)]
    pub running: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudInfo {
    pub available: bool,
    /// Why iCloud is not available, in the user's words.
    pub reason: Option<String>,
    pub push_registered: bool,
    /// The pushes received since the server started.
    pub pushes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientInfo {
    pub kind: ClientKind,
    pub version: String,
}

/// Why a server of this build refuses a client's handshake: the protocols the client speaks, `(oldest, newest)`, share
/// none with the server's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoCommonProtocol {
    pub client: (u32, u32),
}

impl std::fmt::Display for NoCommonProtocol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (oldest, newest) = self.client;
        write!(
            f,
            "client speaks protocols {oldest}–{newest}, server {OLDEST_PROTOCOL}–{PROTOCOL}"
        )
    }
}

impl std::error::Error for NoCommonProtocol {}

/// The protocol a server of this build uses with a client that says `hello`, or why there is none.
pub fn negotiate(hello: &Hello) -> Result<u32, NoCommonProtocol> {
    let (oldest, newest) = hello.protocols;
    let protocol = newest.min(PROTOCOL);
    if oldest > newest || protocol < oldest.max(OLDEST_PROTOCOL) {
        return Err(NoCommonProtocol {
            client: hello.protocols,
        });
    }
    Ok(protocol)
}

#[cfg(test)]
mod tests;
