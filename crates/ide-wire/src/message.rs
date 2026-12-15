use serde::{Deserialize, Serialize};

/// The protocol this build speaks best.
pub const PROTOCOL: u32 = 1;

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
    /// A Mac client's windows as an `ide_companion::Report` in JSON text, which the server keeps (stage 5); answered
    /// with [`Reply::Companion`] carrying the `ide_companion::Adopt` list of what the client opens as tabs.
    ReportWorkspaces(String),
    /// The remote workspaces a Mac has open on this machine, which the server keeps for the iPhone while no client is
    /// connected, with the trust the user gave each on that Mac (docs/phase-22.md, stage 6d); `by` names the Mac, and
    /// the list replaces what it held before. Answered with [`Reply::Done`].
    HoldWorkspaces {
        by: String,
        workspaces: Vec<HeldWorkspace>,
    },
    /// The workspaces and tabs the server keeps; answered with [`Reply::Companion`].
    Workspaces,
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
            | Call::CompanionSnapshot
            | Call::CompanionThread { .. }
            | Call::CompanionCommand(_)
            | Call::CompanionBridge
            | Call::Factory(_) => Reach::Anywhere,
            Call::PairingCode | Call::PairDevice { .. } => Reach::Local("pairing"),
            Call::Devices => Reach::Local("the list of devices"),
            Call::RevokeDevice { .. } => Reach::Local("revoking a device"),
            Call::Network | Call::SetNetwork(_) => Reach::Local("the network settings"),
            Call::HoldWorkspaces { .. } => Reach::Local("holding workspaces"),
        }
    }
}

/// A remote workspace a Mac has open on the server's machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldWorkspace {
    /// The folder on the server's machine; empty for the home folder, relative ones below it.
    pub folder: std::path::PathBuf,
    pub name: String,
    pub trusted: bool,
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
    /// A question of the Software Factory to a Mac client, an `ide_leitstand::wire::Ask` in JSON text, for what the
    /// server never reads itself (R126); the client answers with [`Call::Answer`] of the same id.
    FactoryAsk { id: i64, ask: String },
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
mod tests {
    use super::*;

    #[test]
    fn every_message_survives_the_round_trip() {
        let messages = [
            Message::Call {
                id: 7,
                call: Call::Hello(Hello::new(ClientKind::Mac, "1.2.3")),
            },
            Message::Call {
                id: 8,
                call: Call::Status,
            },
            Message::Reply {
                id: 8,
                reply: Reply::Status(Status {
                    instance: "a".into(),
                    version: "1".into(),
                    pid: 4,
                    started: 5,
                    clients: vec![ClientInfo {
                        kind: ClientKind::Bridge,
                        version: "1".into(),
                    }],
                    build: "7-8".into(),
                    icloud: None,
                    factory_off: None,
                    running: Some(vec!["claude".into()]),
                }),
            },
            Message::Reply {
                id: 9,
                reply: Reply::Refused { reason: "no".into() },
            },
            Message::Event {
                seq: 1,
                event: Event::Ending,
            },
            Message::Event {
                seq: 2,
                event: Event::Ask {
                    id: 3,
                    ask: Ask::Diagnostics {
                        root: "/w".into(),
                        path: Some("/w/src/main.rs".into()),
                    },
                },
            },
            Message::Call {
                id: 10,
                call: Call::Answer {
                    id: 3,
                    answer: Some("[]".into()),
                },
            },
        ];
        for message in messages {
            assert_eq!(Message::from_body(&message.to_body()).unwrap(), message);
        }
    }

    #[test]
    fn a_status_from_an_older_server_does_not_say_what_runs() {
        let old = r#"{"instance":"i","version":"1.0.34","pid":1,"started":0,"clients":[]}"#;
        let status: Status = serde_json::from_str(old).unwrap();
        assert_eq!(status.running, None);
    }

    #[test]
    fn the_handshake_takes_the_newest_protocol_both_speak() {
        assert_eq!(negotiate(&Hello::new(ClientKind::Cli, "x")), Ok(PROTOCOL));
        let newer = Hello {
            protocols: (OLDEST_PROTOCOL, PROTOCOL + 5),
            ..Hello::new(ClientKind::Mac, "x")
        };
        assert_eq!(negotiate(&newer), Ok(PROTOCOL));
    }

    #[test]
    fn the_handshake_refuses_a_client_too_new_or_too_old() {
        let too_new = Hello {
            protocols: (PROTOCOL + 1, PROTOCOL + 2),
            ..Hello::new(ClientKind::Mac, "x")
        };
        assert_eq!(
            negotiate(&too_new).map_err(|error| error.to_string()),
            Err(format!(
                "client speaks protocols {}–{}, server {OLDEST_PROTOCOL}–{PROTOCOL}",
                PROTOCOL + 1,
                PROTOCOL + 2
            ))
        );
        let backwards = Hello {
            protocols: (2, 1),
            ..Hello::new(ClientKind::Mac, "x")
        };
        assert!(negotiate(&backwards).is_err());
    }

    /// The variants of [`Call`], which [`variant`] numbers.
    const VARIANTS: usize = 30;

    /// The variant's place in [`network_rights`]; without a wildcard, a new variant fails to compile here too.
    fn variant(call: &Call) -> usize {
        match call {
            Call::Hello(_) => 0,
            Call::Status => 1,
            Call::Shutdown => 2,
            Call::Restart => 3,
            Call::OpenTerminal(_) => 4,
            Call::Attach { .. } => 5,
            Call::Resize { .. } => 6,
            Call::Terminals => 7,
            Call::CloseTerminal { .. } => 8,
            Call::StartSession(_) => 9,
            Call::Session { .. } => 10,
            Call::SessionHandle { .. } => 11,
            Call::EndSession { .. } => 12,
            Call::Sessions => 13,
            Call::Answer { .. } => 14,
            Call::PairingCode => 15,
            Call::Devices => 16,
            Call::RevokeDevice { .. } => 17,
            Call::Network => 18,
            Call::SetNetwork(_) => 19,
            Call::PairDevice { .. } => 20,
            Call::NotOverNetwork { .. } => 21,
            Call::ReportWorkspaces(_) => 22,
            Call::HoldWorkspaces { .. } => 23,
            Call::Workspaces => 24,
            Call::CompanionSnapshot => 25,
            Call::CompanionThread { .. } => 26,
            Call::CompanionCommand(_) => 27,
            Call::CompanionBridge => 28,
            Call::Factory(_) => 29,
        }
    }

    /// Every variant once, with the rights it had when the mapping was made explicit (E321).
    fn network_rights() -> Vec<(Call, Reach)> {
        let spec = TerminalSpec {
            program: TerminalProgram::LoginShell("/bin/zsh".into()),
            cwd: "/".into(),
            columns: 80,
            rows: 24,
            env: Vec::new(),
            shell_integration: false,
            ssh_integration: false,
            scrollback: 0,
            name: None,
        };
        let settings = crate::NetworkSettings {
            listen: crate::Listen::Automatic,
            port: 7341,
        };
        let any = Reach::Anywhere;
        vec![
            (Call::Hello(Hello::new(ClientKind::Phone, "1")), any),
            (Call::Status, any),
            (Call::Shutdown, any),
            (Call::Restart, any),
            (Call::OpenTerminal(spec), any),
            (
                Call::Attach {
                    id: 1,
                    columns: 80,
                    rows: 24,
                },
                any,
            ),
            (
                Call::Resize {
                    id: 1,
                    columns: 80,
                    rows: 24,
                },
                any,
            ),
            (Call::Terminals, any),
            (Call::CloseTerminal { id: 1 }, any),
            (Call::StartSession("{}".into()), any),
            (
                Call::Session {
                    id: 1,
                    command: "{}".into(),
                },
                any,
            ),
            (
                Call::SessionHandle {
                    id: 1,
                    call: "{}".into(),
                },
                any,
            ),
            (Call::EndSession { id: 1 }, any),
            (Call::Sessions, any),
            (Call::Answer { id: 1, answer: None }, any),
            (Call::PairingCode, Reach::Local("pairing")),
            (Call::Devices, Reach::Local("the list of devices")),
            (Call::RevokeDevice { id: "d".into() }, Reach::Local("revoking a device")),
            (Call::Network, Reach::Local("the network settings")),
            (Call::SetNetwork(settings), Reach::Local("the network settings")),
            (Call::PairDevice { name: "x".into() }, Reach::Local("pairing")),
            (Call::NotOverNetwork { call: "pairing".into() }, any),
            (Call::ReportWorkspaces("{}".into()), any),
            (
                Call::HoldWorkspaces {
                    by: "mac".into(),
                    workspaces: Vec::new(),
                },
                Reach::Local("holding workspaces"),
            ),
            (Call::Workspaces, any),
            (Call::CompanionSnapshot, any),
            (Call::CompanionThread { session: "1".into() }, any),
            (Call::CompanionCommand("{}".into()), any),
            (Call::CompanionBridge, any),
            (Call::Factory("{}".into()), any),
        ]
    }

    #[test]
    fn every_call_keeps_the_network_rights_it_had() {
        let rights = network_rights();
        let places: Vec<usize> = rights.iter().map(|(call, _)| variant(call)).collect();
        assert_eq!(places, (0..VARIANTS).collect::<Vec<_>>(), "each variant once, in order");
        for (call, reach) in rights {
            assert_eq!(call.reach(), reach, "{call:?}");
        }
    }

    #[test]
    fn a_broken_body_is_an_error_not_a_panic() {
        assert!(Message::from_body(b"{\"type\":\"call\"").is_err());
        assert!(Message::from_body(b"{\"type\":\"nonsense\"}").is_err());
    }
}
