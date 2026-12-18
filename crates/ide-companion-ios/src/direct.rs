//! The direct way to a Dango server (docs/phase-22.md, E292, E293): over the network, with the Tailscale app's VPN on
//! or through a tunnel, the iPhone pairs once with the code the server shows and then talks `ide-wire` over TLS with
//! the server's pinned certificate. The app uses it first and iCloud when no paired server answers.
//!
//! While a paired server answers, the app reads its snapshot and threads and sends it its commands this way, in the
//! very shape iCloud brings them and under the same ids, so a server seen both ways is listed once (`routes`); a
//! server that does not answer, or a command that cannot go this way, takes iCloud. A server of an older build, which
//! does not know the iPhone's calls, is shown with its terminals only.

#[cfg(target_os = "ios")]
mod keychain;
pub(crate) mod pool;
#[cfg(target_os = "ios")]
pub(crate) mod screen;

use std::collections::BTreeMap;
use std::io::{self, Write as _};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_companion::{Action, Answered, Command, Detail, Device, Kind, Publication, Session, Snapshot, Workspace};
use ide_wire_net::Credentials;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The `ide-wire` protocol this app speaks; it follows `ide_wire::PROTOCOL`, which a test on the Mac compares.
pub(crate) const PROTOCOL: u32 = 4;

/// The oldest protocol it still speaks, so it reaches a server that was not updated yet (R120).
const OLDEST_PROTOCOL: u32 = 1;
/// How long a server may take to admit the iPhone.
const DIAL: Duration = Duration::from_secs(4);
/// How long a server may take to answer a call.
const ASK: Duration = Duration::from_secs(5);
/// How long a server may take for a command that starts or wakes an agent, which it gives 30 s (E410).
const START: Duration = Duration::from_secs(35);
/// How long a server may take for any other command that acts on a session, which it may hand to a Mac client.
const ACT: Duration = Duration::from_secs(15);
/// The largest frame the app takes from a server.
const MAX_FRAME: usize = 32 * 1024 * 1024;

/// A server the iPhone paired with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Server {
    /// The name the user knows it by, the address it paired at unless they gave another.
    pub(crate) name: String,
    /// Where it is reached, each as `host:port`, tried in turn.
    pub(crate) addresses: Vec<String>,
    pub(crate) credentials: Credentials,
}

/// Pairs with the server at `address` with the `code` it shows, as the device called `device`.
pub(crate) fn pair(address: &str, code: &str, device: &str) -> io::Result<Server> {
    let address = with_port(address);
    let credentials = ide_wire_net::dial::pair(&address, code, device, DIAL)?;
    Ok(Server {
        name: address
            .rsplit_once(':')
            .map_or(address.as_str(), |(host, _)| host)
            .to_string(),
        addresses: vec![address],
        credentials,
    })
}

/// `address` with the server's default port when it names none.
pub(crate) fn with_port(address: &str) -> String {
    let address = address.trim();
    let port = ide_wire_net::DEFAULT_PORT;
    if address.parse::<std::net::SocketAddr>().is_ok() {
        return address.to_string();
    }
    if let Ok(std::net::IpAddr::V6(v6)) = address.parse::<std::net::IpAddr>() {
        return format!("[{v6}]:{port}");
    }
    match address.rsplit_once(':') {
        Some((host, number)) if !host.contains(':') && number.parse::<u16>().is_ok() => address.to_string(),
        _ => format!("{address}:{port}"),
    }
}

/// The server's state, as much of `ide_wire::Status` as the app shows.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct Status {
    pub(crate) instance: String,
    pub(crate) version: String,
    pub(crate) started: u64,
    /// The server's clock when it answered, in milliseconds since 1970; an older server does not say.
    #[serde(default)]
    pub(crate) now_ms: Option<u64>,
}

/// One terminal, as much of `ide_wire::TerminalInfo` as the app shows.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct Terminal {
    pub(crate) id: u64,
    pub(crate) cwd: PathBuf,
    pub(crate) title: String,
    pub(crate) foreground: Option<String>,
    pub(crate) running: bool,
    #[serde(default)]
    pub(crate) name: Option<String>,
}

/// A conversation with a paired server.
pub(crate) struct Connection {
    stream: UnixStream,
    next: i64,
    /// The address that answered.
    pub(crate) address: String,
}

impl Connection {
    /// Reaches `server` at the first of its addresses that admits the iPhone, and introduces the app at `version`.
    pub(crate) fn open(server: &Server, version: &str) -> io::Result<Connection> {
        let mut why = io::Error::new(io::ErrorKind::NotFound, "the server has no address");
        for address in &server.addresses {
            match ide_wire_net::dial::open(address, &server.credentials, DIAL) {
                Ok(stream) => {
                    stream.set_read_timeout(Some(ASK))?;
                    let mut connection = Connection {
                        stream,
                        next: 0,
                        address: address.clone(),
                    };
                    let hello =
                        json!({ "client": "phone", "version": version, "protocols": [OLDEST_PROTOCOL, PROTOCOL] });
                    connection.call(json!({ "call": "hello", "with": hello }), "welcome")?;
                    return Ok(connection);
                }
                Err(error) => why = error,
            }
        }
        Err(why)
    }

    pub(crate) fn status(&mut self) -> io::Result<Status> {
        let with = self.call(json!({ "call": "status" }), "status")?;
        serde_json::from_value(with).map_err(io::Error::other)
    }

    pub(crate) fn terminals(&mut self) -> io::Result<Vec<Terminal>> {
        let with = self.call(json!({ "call": "terminals" }), "terminals")?;
        serde_json::from_value(with).map_err(io::Error::other)
    }

    /// The JSON text of the server's answer to a call about the iPhone.
    fn companion(&mut self, call: Value) -> io::Result<String> {
        let with = self.call(call, "companion")?;
        with.as_str()
            .map(str::to_owned)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "an unexpected answer"))
    }

    /// The server's snapshot, as it writes it to iCloud.
    pub(crate) fn companion_snapshot(&mut self) -> io::Result<Snapshot> {
        let json = self.companion(json!({ "call": "companion_snapshot" }))?;
        Snapshot::from_json(&json).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "not a snapshot"))
    }

    /// The thread record of agent session `session`, as it writes it to iCloud.
    pub(crate) fn companion_thread(&mut self, session: &str) -> io::Result<String> {
        self.companion(json!({ "call": "companion_thread", "with": { "session": session } }))
    }

    /// Has the server carry out `command`, answered as its receipt and detail would, waiting as long as
    /// [`patience`] gives it.
    pub(crate) fn companion_command(&mut self, command: &Command) -> io::Result<Answered> {
        let text = ide_companion::to_json(command);
        self.stream.set_read_timeout(Some(patience(&command.action)))?;
        let json = self.companion(json!({ "call": "companion_command", "with": text }));
        self.stream.set_read_timeout(Some(ASK))?;
        ide_companion::from_json(&json?).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "not an answer"))
    }

    /// Sends `call` and waits for its reply, which must be `expected`; events in between are passed over.
    fn call(&mut self, call: Value, expected: &str) -> io::Result<Value> {
        self.next += 1;
        let id = self.next;
        let body = serde_json::to_vec(&json!({ "type": "call", "id": id, "call": call })).map_err(io::Error::other)?;
        ide_wire_net::write_frame(&mut self.stream, &body)?;
        self.stream.flush()?;
        loop {
            let body = ide_wire_net::read_frame_up_to(&mut self.stream, MAX_FRAME)?
                .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "the server hung up"))?;
            let message: Value = serde_json::from_slice(&body).map_err(io::Error::other)?;
            if message["type"] != "reply" || message["id"] != id {
                continue;
            }
            let reply = &message["reply"];
            return match reply["reply"].as_str() {
                Some(kind) if kind == expected => Ok(reply["with"].clone()),
                Some("refused") => Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    reply["with"]["reason"].as_str().unwrap_or("refused").to_string(),
                )),
                _ => Err(io::Error::new(io::ErrorKind::InvalidData, "an unexpected answer")),
            };
        }
    }
}

/// The servers the iPhone paired with.
#[cfg(target_os = "ios")]
pub(crate) fn saved() -> Vec<Server> {
    keychain::load()
}

/// Takes the servers of `grants` the keychain lacks into it, and says whether any came.
#[cfg(target_os = "ios")]
pub(crate) fn take_grants(grants: &[String]) -> bool {
    let Some(servers) = with_grants(&keychain::load(), grants) else {
        return false;
    };
    match keychain::save(&servers) {
        Ok(()) => true,
        Err(why) => {
            eprintln!("companion: cannot keep the servers a Mac handed on: {why}");
            false
        }
    }
}

/// `saved` with the servers of `grants`, each the JSON of an `ide_companion::Grant`, whose certificate it lacks; one
/// takes the place of a saved server of the same name, whose certificate changed. `None` when nothing is new.
pub(crate) fn with_grants(saved: &[Server], grants: &[String]) -> Option<Vec<Server>> {
    let mut servers = saved.to_vec();
    let mut added = false;
    for server in grants
        .iter()
        .filter_map(|grant| serde_json::from_str::<Server>(grant).ok())
    {
        if (servers.iter()).any(|known| known.credentials.fingerprint == server.credentials.fingerprint) {
            continue;
        }
        servers.retain(|known| known.name != server.name);
        servers.push(server);
        added = true;
    }
    added.then_some(servers)
}

/// The servers that answered the last read, by the prefix of their ids.
static ROUTES: std::sync::Mutex<Vec<(String, Server)>> = std::sync::Mutex::new(Vec::new());

fn routes() -> std::sync::MutexGuard<'static, Vec<(String, Server)>> {
    ROUTES.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The paired server whose ids start with `prefix`, if it answered the last read.
pub(crate) fn route(prefix: &str) -> Option<Server> {
    (routes().iter())
        .find(|(known, _)| known == prefix)
        .map(|(_, server)| server.clone())
}

/// Whether `server` answered when it was last reached.
pub(crate) fn connected(server: &Server) -> bool {
    routes().iter().any(|(_, known)| known == server)
}

/// Remembers that `server` answered with `snapshot` outside a read of all servers.
pub(crate) fn answered(server: &Server, snapshot: &Snapshot) {
    let Some(prefix) = snapshot.prefix() else { return };
    let mut routes = routes();
    routes.retain(|(known, _)| *known != prefix);
    routes.push((prefix, server.clone()));
}

/// The record name iCloud keeps the snapshot of the server with ids starting `prefix` under.
fn record(prefix: &str) -> String {
    format!("mac-{prefix}")
}

/// What `snapshot` reads as from iCloud, read now: its ids' prefix names its record, so the same server read both
/// ways is one entry.
pub(crate) fn publication(server: &str, snapshot: Snapshot, now: f64) -> (Option<String>, Publication) {
    let prefix = snapshot.prefix();
    let record = prefix.as_deref().map_or_else(|| format!("direct-{server}"), record);
    let publication = Publication {
        record,
        modified: now,
        snapshot,
    };
    (prefix, publication)
}

/// Reads every server of `servers` that answers, at `now` in seconds since 1970, and remembers which answered.
pub(crate) fn read_all(servers: &[Server], version: &str, now: f64) -> Vec<Publication> {
    let mut found = Vec::new();
    let mut answered = Vec::new();
    for server in servers {
        let read = pool::with(server, version, |connection| {
            measure(connection);
            read_one(server, connection)
        });
        let Ok(snapshot) = read else { continue };
        let (prefix, publication) = publication(&server.name, snapshot, now);
        if let Some(prefix) = prefix {
            answered.push((prefix, server.clone()));
        }
        found.push(publication);
    }
    *routes() = answered;
    found
}

/// Measures this iPhone's clock against the server's when a measure is due (E422).
#[cfg(target_os = "ios")]
fn measure(connection: &mut Connection) {
    let before = crate::clock::start();
    if !crate::clock::due(before) {
        return;
    }
    if let Ok(Status {
        now_ms: Some(server), ..
    }) = connection.status()
    {
        crate::clock::measured(before, server as f64);
    }
}

#[cfg(not(target_os = "ios"))]
fn measure(_connection: &mut Connection) {}

/// The snapshot of `server` on `connection`; an older server knows only its terminals.
fn read_one(server: &Server, connection: &mut Connection) -> io::Result<Snapshot> {
    match connection.companion_snapshot() {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            let status = connection.status()?;
            Ok(snapshot(&server.name, &status, &connection.terminals()?))
        }
        read => read,
    }
}

/// Whether `error` is a server's refusal of a command it does not know, which an older server gives.
pub(crate) fn too_old(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::PermissionDenied && error.to_string() == "not a command"
}

/// How long the server may take to answer `action` before the iPhone sends it again over iCloud.
pub(crate) fn patience(action: &Action) -> Duration {
    match action {
        Action::NewThread { .. } | Action::NewTerminal { .. } | Action::Prompt { .. } => START,
        Action::Fetch(_) | Action::Watch { .. } => ASK,
        _ => ACT,
    }
}

/// Has `server` carry out `command`; one that may take longer than a read goes on a connection of its own, so the
/// reads of the open thread do not wait behind it.
pub(crate) fn command(server: &Server, version: &str, command: &Command) -> io::Result<Answered> {
    if patience(&command.action) > ASK {
        return pool::alone(server, version, |connection| connection.companion_command(command));
    }
    pool::with(server, version, |connection| connection.companion_command(command))
}

/// The thread record of session `session` on `server`.
pub(crate) fn thread(server: &Server, version: &str, session: &str) -> io::Result<String> {
    pool::with(server, version, |connection| connection.companion_thread(session))
}

/// The last lines of terminal `session` on `server`, as its live record would hold them.
pub(crate) fn live(server: &Server, version: &str, session: &str, now: f64) -> Option<(f64, Detail)> {
    let command = Command {
        id: format!("direct-{now}"),
        sent: now,
        action: ide_companion::Action::Fetch(ide_companion::Want::Terminal {
            session: session.to_owned(),
        }),
    };
    let answered = self::command(server, version, &command).ok()?;
    answered.detail.map(|detail| (now, detail))
}

/// The server's terminals as a snapshot of `server`, one workspace per folder, in the shape iCloud brings; ids start
/// with `direct:` so they never meet those of a snapshot from iCloud.
pub(crate) fn snapshot(server: &str, status: &Status, terminals: &[Terminal]) -> Snapshot {
    let mut folders: BTreeMap<&Path, Vec<Session>> = BTreeMap::new();
    for terminal in terminals {
        let title = if terminal.title.is_empty() {
            terminal.name.clone().unwrap_or_else(|| folder_name(&terminal.cwd))
        } else {
            terminal.title.clone()
        };
        folders.entry(&terminal.cwd).or_default().push(Session {
            id: format!("direct:{}:t{}", status.instance, terminal.id),
            workspace: workspace_id(status, &terminal.cwd),
            kind: Kind::Terminal,
            title,
            detail: terminal.foreground.clone().unwrap_or_default(),
            status: if terminal.running {
                ide_companion::Status::Running
            } else {
                ide_companion::Status::Idle
            },
            agent: None,
            finished: 0,
            thread: None,
            command: None,
            tab: None,
        });
    }
    let mut snapshot = Snapshot {
        mac: server.to_owned(),
        device: Device::Linux,
        ..Snapshot::default()
    };
    for (folder, sessions) in folders {
        snapshot.workspaces.push(Workspace {
            id: workspace_id(status, folder),
            name: folder_name(folder),
            path: folder.display().to_string(),
            mac: server.to_owned(),
            remote: Some(server.to_owned()),
            agents: Vec::new(),
            trusted: false,
            runs_untrusted: true,
            orders: false,
            git: None,
            ci: None,
            served: None,
        });
        snapshot.sessions.extend(sessions);
    }
    snapshot
}

fn workspace_id(status: &Status, folder: &Path) -> String {
    format!("direct:{}:{}", status.instance, folder.display())
}

fn folder_name(folder: &Path) -> String {
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_without_a_port_gets_the_default_one() {
        let port = ide_wire_net::DEFAULT_PORT;
        assert_eq!(with_port("box.tailnet.ts.net"), format!("box.tailnet.ts.net:{port}"));
        assert_eq!(with_port("100.64.1.2:9000"), "100.64.1.2:9000");
        assert_eq!(with_port("fd7a:115c:a1e0::1"), format!("[fd7a:115c:a1e0::1]:{port}"));
        assert_eq!(with_port("[fd7a:115c:a1e0::1]:9000"), "[fd7a:115c:a1e0::1]:9000");
    }

    fn grant(name: &str, fingerprint: char) -> String {
        ide_companion::to_json(&ide_companion::Grant {
            name: name.into(),
            addresses: vec!["100.64.0.1:7341".into()],
            credentials: ide_companion::GrantKey {
                device: "d".into(),
                key: "11".repeat(32),
                fingerprint: fingerprint.to_string().repeat(64),
            },
        })
    }

    #[test]
    fn a_server_a_mac_handed_on_joins_the_paired_ones_once() {
        let servers = with_grants(&[], &[grant("evo-1", 'a'), "not a grant".into()]).expect("a new server");
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0].addresses, ["100.64.0.1:7341"]);
        assert_eq!(with_grants(&servers, &[grant("evo-1", 'a')]), None, "known already");
        let renewed = with_grants(&servers, &[grant("evo-1", 'b')]).expect("a new certificate");
        assert_eq!(renewed.len(), 1, "in place of the old one");
        assert_ne!(renewed[0].credentials.fingerprint, servers[0].credentials.fingerprint);
    }

    #[test]
    fn terminals_become_sessions_of_one_workspace_per_folder() {
        let status = Status {
            instance: "7-1".into(),
            version: "1".into(),
            started: 1,
            now_ms: None,
        };
        let terminal = |id, cwd: &str| Terminal {
            id,
            cwd: cwd.into(),
            title: String::new(),
            foreground: Some("claude".into()),
            running: true,
            name: None,
        };
        let snapshot = snapshot(
            "box",
            &status,
            &[terminal(1, "/w/a"), terminal(2, "/w/a"), terminal(3, "/w/b")],
        );
        assert_eq!(snapshot.workspaces.len(), 2);
        assert_eq!(snapshot.sessions.len(), 3);
        assert_eq!(snapshot.sessions[0].title, "a");
        assert_eq!(snapshot.sessions[0].detail, "claude");
        assert!(
            snapshot
                .sessions
                .iter()
                .all(|session| session.id.starts_with("direct:"))
        );
    }

    #[test]
    fn a_direct_snapshot_is_listed_under_the_record_icloud_keeps_it_under() {
        let mut snapshot = Snapshot::default();
        snapshot.workspaces.push(Workspace {
            id: "abc.def.0-w1".into(),
            name: "app".into(),
            path: "~/app".into(),
            mac: "Studio".into(),
            remote: None,
            agents: Vec::new(),
            trusted: true,
            runs_untrusted: false,
            orders: false,
            git: None,
            ci: None,
            served: None,
        });
        let (prefix, publication) = publication("box", snapshot.clone(), 5.0);
        assert_eq!(prefix.as_deref(), Some("abc.def.0"));
        assert_eq!(publication.record, "mac-abc.def.0");
        let icloud = Publication {
            record: "mac-abc.def.0".into(),
            modified: 4.0,
            snapshot,
        };
        let mut shown = vec![icloud];
        Publication::take_in(&mut shown, &publication.record.clone(), Some(publication));
        assert_eq!(shown.len(), 1, "one entry for a server read both ways");
        assert!((shown[0].modified - 5.0).abs() < f64::EPSILON);
    }

    #[test]
    fn a_server_that_answered_counts_as_connected() {
        let server = |name: &str| serde_json::from_str::<Server>(&grant(name, 'c')).unwrap();
        let snapshot = Snapshot {
            prefix: "connected.1".into(),
            ..Snapshot::default()
        };
        answered(&server("box-connected"), &snapshot);
        assert!(connected(&server("box-connected")));
        assert!(!connected(&server("box-silent")));
    }

    #[test]
    fn a_server_without_workspaces_is_listed_under_its_prefix_and_routed() {
        let empty = Snapshot {
            prefix: "srv.1.0".into(),
            ..Snapshot::default()
        };
        let (prefix, publication) = publication("box", empty, 5.0);
        assert_eq!(prefix.as_deref(), Some("srv.1.0"));
        assert_eq!(publication.record, "mac-srv.1.0");
        let (prefix, older) = publication_of_older();
        assert_eq!(prefix, None);
        assert_eq!(older.record, "direct-box");
        assert!(too_old(&io::Error::new(
            io::ErrorKind::PermissionDenied,
            "not a command"
        )));
        assert!(!too_old(&io::Error::new(io::ErrorKind::PermissionDenied, "refused")));
    }

    /// The read timeout `command` runs under on a connection whose server reads the call, reports the timeout its
    /// socket has then and refuses it; with the timeout the connection has afterwards. The server's end stays open,
    /// as macOS refuses a socket option on a socket whose peer closed.
    fn timeouts_of(action: Action) -> (Option<Duration>, Option<Duration>) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        ours.set_read_timeout(Some(ASK)).unwrap();
        let watched = ours.try_clone().unwrap();
        let server = std::thread::spawn(move || {
            let mut theirs = theirs;
            let body = ide_wire_net::read_frame_up_to(&mut theirs, MAX_FRAME).unwrap().unwrap();
            let during = watched.read_timeout().unwrap();
            let id = serde_json::from_slice::<Value>(&body).unwrap()["id"].clone();
            let refused =
                json!({ "type": "reply", "id": id, "reply": { "reply": "refused", "with": { "reason": "no" } } });
            ide_wire_net::write_frame(&mut theirs, &serde_json::to_vec(&refused).unwrap()).unwrap();
            (during, theirs)
        });
        let mut connection = Connection {
            stream: ours,
            next: 0,
            address: "test".into(),
        };
        let command = Command {
            id: "c-1".into(),
            sent: 0.0,
            action,
        };
        let answered = connection.companion_command(&command);
        let (during, _open) = server.join().unwrap();
        assert_eq!(answered.unwrap_err().to_string(), "no", "the server refused it");
        (during, connection.stream.read_timeout().unwrap())
    }

    #[test]
    fn a_command_waits_as_long_as_its_kind_needs_and_the_connection_then_reads_quickly_again() {
        let session = || "s-1".to_string();
        let start = Action::NewTerminal {
            workspace: "w".into(),
            command: None,
        };
        let fetch = Action::Fetch(ide_companion::Want::Terminal { session: session() });
        let act = Action::Stop { session: session() };
        for (action, wanted) in [(start, START), (fetch, ASK), (act, ACT)] {
            assert_eq!(timeouts_of(action), (Some(wanted), Some(ASK)));
        }
        assert!(
            START > Duration::from_secs(30),
            "longer than the server waits for an agent to start"
        );
    }

    fn publication_of_older() -> (Option<String>, Publication) {
        publication("box", Snapshot::default(), 5.0)
    }

    #[test]
    fn the_iphones_calls_are_ide_wire_calls() {
        for (call, expected) in [
            (
                json!({ "call": "companion_snapshot" }),
                ide_wire::Call::CompanionSnapshot,
            ),
            (
                json!({ "call": "companion_thread", "with": { "session": "p-a1" } }),
                ide_wire::Call::CompanionThread { session: "p-a1".into() },
            ),
            (
                json!({ "call": "companion_command", "with": "{}" }),
                ide_wire::Call::CompanionCommand("{}".into()),
            ),
        ] {
            let body = json!({ "type": "call", "id": 1, "call": call }).to_string();
            let parsed = ide_wire::Message::from_body(body.as_bytes()).unwrap();
            assert_eq!(parsed, ide_wire::Message::Call { id: 1, call: expected });
        }
        let reply = ide_wire::Message::Reply {
            id: 2,
            reply: ide_wire::Reply::Companion("{\"x\":1}".into()),
        };
        let value: Value = serde_json::from_slice(&reply.to_body()).unwrap();
        assert_eq!(value["reply"]["reply"], "companion");
        assert_eq!(value["reply"]["with"], "{\"x\":1}");
    }

    /// The app speaks `ide-wire` without its crate, which does not build for iOS; this holds the two together.
    #[test]
    fn the_hand_made_frames_are_ide_wire_messages() {
        assert_eq!(PROTOCOL, ide_wire::PROTOCOL);
        assert_eq!(OLDEST_PROTOCOL, ide_wire::OLDEST_PROTOCOL);
        let hello = json!({ "type": "call", "id": 1, "call": { "call": "hello", "with":
            { "client": "phone", "version": "1", "protocols": [PROTOCOL, PROTOCOL] } } });
        let parsed = ide_wire::Message::from_body(hello.to_string().as_bytes()).unwrap();
        assert!(matches!(
            parsed,
            ide_wire::Message::Call {
                call: ide_wire::Call::Hello(_),
                ..
            }
        ));
        let terminals = ide_wire::Message::Reply {
            id: 2,
            reply: ide_wire::Reply::Terminals(vec![ide_wire::TerminalInfo {
                id: 4,
                cwd: "/w".into(),
                title: "t".into(),
                foreground: None,
                running: true,
                name: None,
                pid: 0,
            }]),
        };
        let value: Value = serde_json::from_slice(&terminals.to_body()).unwrap();
        assert_eq!(value["reply"]["reply"], "terminals");
        let list: Vec<Terminal> = serde_json::from_value(value["reply"]["with"].clone()).unwrap();
        assert_eq!(list[0].id, 4);
    }
}
