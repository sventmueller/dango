use serde::{Deserialize, Serialize};

/// The protocol this build speaks best.
pub const PROTOCOL: u32 = 4;

/// The first protocol that knows [`Call::Ping`], [`Call::SessionList`], the calls with a client's id
/// ([`Call::StartSessionOnce`], [`Call::SessionOnce`], [`Call::SessionHandleOnce`]) and their replies, and that
/// answers a call it cannot read with [`Reply::Malformed`] (docs/phase-29.md, E424, E428, E434).
pub const SESSIONS_PROTOCOL: u32 = 3;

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
    /// [`Call::Restart`] if nothing runs in the server as it takes the call; answered with [`Reply::Done`], or with
    /// [`Reply::Status`] naming the work that keeps it (E450).
    RestartIfIdle,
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
    /// [`Call::StartSession`] under the client's id `key`, made before the first try: a repeated key starts no second
    /// session but gets the first one's answer, or [`Reply::Running`] while it still starts (E428).
    StartSessionOnce {
        key: String,
        launch: String,
    },
    /// [`Call::Session`] under the client's id `once`, which the server runs at most once and keeps with its answer
    /// over a restart (E424): a repeat gets the recorded answer, [`Reply::Running`] while it runs, or
    /// [`Reply::Unclear`] when it was running as the server stopped.
    SessionOnce {
        id: u64,
        command: String,
        once: String,
    },
    /// [`Call::SessionHandle`] under the client's id `once`, as [`Call::SessionOnce`].
    SessionHandleOnce {
        id: u64,
        call: String,
        once: String,
    },
    /// Every session the server runs, the released ones included, with the agent's id of each; answered with
    /// [`Reply::SessionList`].
    SessionList,
    /// The client's sign of life; answered with [`Reply::Pong`].
    Ping,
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
    /// The tabs of the workspace `workspace`, of every workspace of the list when `None`; answered with
    /// [`Reply::Tabs`] (docs/phase-30.md, E436).
    Tabs {
        #[serde(default)]
        workspace: Option<String>,
    },
    /// Opens a tab and starts what it runs, once per key (E437); answered with [`Reply::Tab`], with
    /// [`Reply::Running`] or [`Reply::Unclear`] like [`Call::StartSessionOnce`]. In an untrusted folder the tab is
    /// opened and nothing starts (E22).
    OpenTab(crate::NewTab),
    /// Starts the session or terminal of tab `tab` where none runs, as after a restart of the server or once its folder
    /// is trusted: an agent resumes its conversation. A client may give the launch, the tab's own is taken otherwise;
    /// answered like [`Call::OpenTab`].
    StartTab {
        key: String,
        tab: String,
        #[serde(default)]
        launch: Option<String>,
    },
    /// Closes the tab on every device and ends its session or terminal (E438); a tab that is gone already counts as
    /// closed.
    CloseTab {
        tab: String,
    },
    /// Answered with [`Reply::Stale`] when the workspace's tabs moved past `revision`, the one the client saw.
    RenameTab {
        tab: String,
        title: String,
        revision: u64,
    },
    /// Puts the tab at place `to` among its workspace's tabs; answered like [`Call::RenameTab`].
    MoveTab {
        tab: String,
        to: usize,
        revision: u64,
    },
    /// Puts a tab a client opened without the server on the list, or finds the one it has (R162); answered with
    /// [`Reply::Tab`].
    RegisterTab(crate::KnownTab),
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
            | Call::RestartIfIdle
            | Call::OpenTerminal(_)
            // As the first call of a connection of its own the server attaches it before it screens network calls.
            | Call::Attach { .. }
            | Call::Resize { .. }
            | Call::Terminals
            | Call::CloseTerminal { .. }
            | Call::StartSession(_)
            | Call::Session { .. }
            | Call::SessionHandle { .. }
            | Call::StartSessionOnce { .. }
            | Call::SessionOnce { .. }
            | Call::SessionHandleOnce { .. }
            | Call::SessionList
            | Call::Ping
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
            | Call::Factory(_)
            | Call::Tabs { .. }
            | Call::OpenTab(_)
            | Call::StartTab { .. }
            | Call::CloseTab { .. }
            | Call::RenameTab { .. }
            | Call::MoveTab { .. }
            | Call::RegisterTab(_) => Reach::Anywhere,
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
    /// The answer to [`Call::Ping`], with the server's instance, which changes with every start.
    Pong { instance: String },
    /// The answer to [`Call::SessionList`].
    SessionList(Vec<SessionEntry>),
    /// The call of that client's id still runs; asking again under the same id gets its answer once it has one.
    Running,
    /// The call of that client's id may or may not have taken effect, as the server stopped while it ran; it is not
    /// run again.
    Unclear { reason: String },
    /// The server could not read the call, as its protocol or format differs from the client's.
    Malformed { reason: String },
    /// The answer to [`Call::Tabs`].
    Tabs(Vec<crate::TabList>),
    /// The tab a call opened, started, found or registered.
    Tab(crate::TabEntry),
}

/// One session in [`Reply::SessionList`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionEntry {
    pub id: u64,
    /// The agent's id of the conversation, which a tab coming back looks for.
    pub resume: Option<String>,
    /// Whether the agent was released while idle; a call to the session starts it again.
    pub parked: bool,
}

/// The id of call `body` and why it cannot be read, where the body is a call with a readable id that does not fit
/// [`Message`]; the server answers such a call with [`Reply::Malformed`] instead of ending the connection.
pub fn unreadable_call(body: &[u8]) -> Option<(i64, String)> {
    unreadable(body, "call")
}

/// The id of reply `body` and why it cannot be read, where it is a reply with a readable id that does not fit
/// [`Message`], as one of a newer server's.
pub fn unreadable_reply(body: &[u8]) -> Option<(i64, String)> {
    unreadable(body, "reply")
}

fn unreadable(body: &[u8], kind: &str) -> Option<(i64, String)> {
    let error = Message::from_body(body).err()?;
    let value: serde_json::Value = serde_json::from_slice(body).ok()?;
    if value.get("type")?.as_str()? != kind {
        return None;
    }
    Some((value.get("id")?.as_i64()?, error.to_string()))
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
    CompanionAsk {
        id: i64,
        action: String,
        /// The iPhone's id of the command, which the client ties to the message it sends; absent from an older
        /// server.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<String>,
    },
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
    /// The tabs of workspace `workspace` changed and are now at this revision; only to clients of
    /// [`crate::TABS_PROTOCOL`] or later.
    TabsChanged { workspace: String, revision: u64 },
}

impl Event {
    /// The oldest protocol whose clients know the event; an older client closes its connection on one it does not.
    pub fn protocol(&self) -> u32 {
        match self {
            Event::WorkspacesChanged { .. } => crate::WORKSPACES_PROTOCOL,
            Event::TabsChanged { .. } => crate::TABS_PROTOCOL,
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
    /// The server's clock when it answered, in milliseconds since 1970, so a client can tell how far its own is off;
    /// `None` from a server too old to say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now_ms: Option<u64>,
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
