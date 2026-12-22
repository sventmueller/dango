//! The direct way to a Dango server (docs/phase-22.md, E292, E293): over the network, with the Tailscale app's VPN on
//! or through a tunnel, the iPhone pairs once with the code the server shows and then talks `ide-wire` over TLS with
//! the server's pinned certificate. The app uses it first and iCloud when no paired server answers.
//!
//! While a paired server answers, the app reads its snapshot and threads and sends it its commands this way, in the
//! very shape iCloud brings them and under the same ids, so a server seen both ways is listed once (`routes`); a
//! server that does not answer, or a command that cannot go this way, takes iCloud. A server without the add-on for the
//! iPhone is shown with its terminals only.

mod answer;
pub(crate) mod attach;
/// What a server can do, by name: the one table of `ide-wire`, which as a whole does not build for iOS.
#[path = "../../ide-wire/src/capability.rs"]
#[cfg_attr(not(test), expect(dead_code, reason = "the iPhone asks for a few of the names only"))]
#[expect(unreachable_pub, reason = "the module is another crate's")]
mod capability;
mod fit;
mod identity;
mod ids;
#[cfg(target_os = "ios")]
mod keychain;
mod known;
mod near;
pub(crate) mod pool;
mod rounds;
#[cfg(target_os = "ios")]
pub(crate) mod screen;
#[cfg(any(target_os = "ios", test))]
mod stored;
mod without_icloud;

use std::collections::BTreeMap;
use std::io::{self, Write as _};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_companion::wire::{PhoneCall, UNKNOWN_COMMAND};
use ide_companion::{Action, Answered, Command, Detail, Device, Kind, Publication, Session, Snapshot, Workspace};
use ide_wire_net::dial::Keyring;
use ide_wire_net::{Credentials, Fingerprint};
use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::{Value, json};

use self::answer::Awaited;
use self::capability::{Capabilities, HEARTBEAT, PHONE, TERMINALS};
use self::fit::{LISTED, Protocols};
#[cfg(target_os = "ios")]
pub(crate) use self::fit::{only_listed, unfit, why_silent};
use self::ids::Ids;
pub(crate) use self::rounds::Heard;
use self::rounds::Routes;
#[cfg(target_os = "ios")]
pub(crate) use self::without_icloud::{
    direct_only, for_icloud, icloud_leads_to, is_refusal, lost_one, server_of, were_direct_only,
};

/// The `ide-wire` protocol this app speaks; it follows `ide_wire::PROTOCOL`, which a test on the Mac compares.
pub(crate) const PROTOCOL: u32 = 6;

/// The oldest protocol it still speaks, so it reaches a server that was not updated yet (R120).
const OLDEST_PROTOCOL: u32 = 6;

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

/// A server the iPhone paired with, which is the one with the certificate it pinned then, whatever it calls itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Server {
    /// The name the user knows it by, the address it paired at unless they gave another.
    pub(crate) name: String,
    /// Where it is reached, each as `host:port`, tried in turn.
    pub(crate) addresses: Vec<String>,
    pub(crate) credentials: Credentials,
    /// The prefix of its ids, once it answered, which no other server may answer under from then on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) prefix: Option<String>,
}

impl Server {
    fn fingerprint(&self) -> Fingerprint {
        self.credentials.fingerprint
    }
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
        prefix: None,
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
    /// The server's clock when it answered, in milliseconds since 1970.
    pub(crate) now_ms: u64,
}

/// The name of the program in front, which stands under its sort.
fn name_in_front<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    let front = Value::deserialize(deserializer)?;
    let name = front.as_object().and_then(|sorts| sorts.values().next());
    Ok(name.and_then(Value::as_str).map(str::to_owned))
}

/// One terminal, as much of `ide_wire::TerminalInfo` as the app shows.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct Terminal {
    #[serde(rename = "terminal")]
    pub(crate) id: u64,
    #[serde(rename = "folder")]
    pub(crate) cwd: PathBuf,
    pub(crate) title: String,
    #[serde(deserialize_with = "name_in_front")]
    pub(crate) front: Option<String>,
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
    /// What the server offers.
    can: Capabilities,
    /// What it takes at most.
    limits: Limits,
}

/// A server's refusal, the source of an error of the kind [`io::ErrorKind::PermissionDenied`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Refused {
    /// Why, in words.
    reason: String,
    /// The reason's name, where the server gives it one.
    code: Option<String>,
    /// It may pass, so the same call may be taken later.
    passing: bool,
    /// The protocols the server speaks, where it shares none with the app.
    protocols: Option<Protocols>,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason)
    }
}

impl std::error::Error for Refused {}

impl Refused {
    fn error(self) -> io::Error {
        io::Error::new(io::ErrorKind::PermissionDenied, self)
    }

    fn of(error: &io::Error) -> Option<&Refused> {
        error.get_ref()?.downcast_ref()
    }
}

/// What came from a server: the answer to a call has its id and no method.
#[derive(Deserialize)]
struct Came {
    #[serde(default)]
    id: Value,
    #[serde(default)]
    method: Option<String>,
    #[serde(default)]
    result: Option<Box<RawValue>>,
    #[serde(default)]
    error: Option<Problem>,
}

/// A refusal as it comes, the `error` of a JSON-RPC response.
#[derive(Deserialize)]
struct Problem {
    #[serde(default)]
    message: String,
    #[serde(default)]
    data: Details,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Details {
    code: Option<String>,
    passing: bool,
    protocols: Value,
}

impl From<Problem> for Refused {
    fn from(problem: Problem) -> Refused {
        Refused {
            reason: problem.message,
            code: problem.data.code,
            passing: problem.data.passing,
            protocols: Protocols::deserialize(problem.data.protocols).ok(),
        }
    }
}

/// The server's terminals as it lists them.
#[derive(Deserialize)]
struct TerminalList {
    terminals: Vec<Terminal>,
}

/// What an add-on of the server answered.
#[derive(Deserialize)]
struct AddonAnswer {
    #[serde(default)]
    answer: Option<Box<RawValue>>,
}

/// The server's side of the greeting, as much of `ide_wire::Welcome` as the app needs.
#[derive(Deserialize)]
struct Welcome {
    #[serde(default)]
    capabilities: Capabilities,
    #[serde(default)]
    limits: Limits,
}

/// What a server takes at most, as much of `ide_wire::Limits` as concerns the app.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
struct Limits {
    message_bytes: Option<u64>,
    silence_ms: Option<u64>,
}

fn invalid(why: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

/// A connection that proved this iPhone's key at the first address of `server` that admits it, and that address: in the
/// local network before all others, then from the one it last answered at.
fn dialed(server: &Server) -> io::Result<(UnixStream, String)> {
    let mut why = io::Error::new(io::ErrorKind::NotFound, "the server has no address");
    let addresses = near::first(routes().addresses(server));
    let kept = kept(server);
    for address in addresses {
        match ide_wire_net::dial::open_kept(&address, &kept, seconds(), DIAL) {
            Ok(stream) => return Ok((stream, address)),
            Err(error) => {
                if ide_wire_net::dial::is_unpaired(&error) {
                    routes().refused(server);
                }
                why = error;
            }
        }
    }
    Err(why)
}

impl Connection {
    /// Reaches `server` at the first of its addresses that admits the iPhone, from the one it last answered at, and
    /// introduces the app at `version`.
    pub(crate) fn open(server: &Server, version: &str) -> io::Result<Connection> {
        let (stream, address) = dialed(server)?;
        stream.set_read_timeout(Some(ASK))?;
        let mut connection = Connection {
            stream,
            next: 0,
            address,
            can: Capabilities::default(),
            limits: Limits::default(),
        };
        let welcome: Welcome = (connection.call("connection/hello", &hello(version)))
            .map_err(|error| fit::greeted(&mut routes(), server, error))?;
        (connection.can, connection.limits) = (welcome.capabilities, welcome.limits);
        routes().reached(server, &connection.address);
        Ok(connection)
    }

    /// Asks for a sign of life, which the server answers without looking at anything (E472).
    fn ping(&mut self) -> io::Result<()> {
        self.call::<IgnoredAny>("connection/ping", &json!({})).map(drop)
    }

    /// How long the app may stay silent before the server ends the connection, where it says so.
    fn silence(&self) -> Option<Duration> {
        self.limits.silence_ms.map(Duration::from_millis)
    }

    pub(crate) fn status(&mut self) -> io::Result<Status> {
        self.call("server/status", &json!({}))
    }

    /// Its terminals; none on a server that holds none.
    pub(crate) fn terminals(&mut self) -> io::Result<Vec<Terminal>> {
        if !self.can.can(TERMINALS) {
            return Ok(Vec::new());
        }
        let list: TerminalList = self.call("terminal/list", &json!({}))?;
        Ok(list.terminals)
    }

    /// The JSON of the server's answer to `call` of its add-on for the iPhone; a server without it is not asked.
    fn companion(&mut self, call: &PhoneCall) -> io::Result<String> {
        if !self.can.can(PHONE) {
            let refused = Refused {
                reason: fit::no_phone().to_owned(),
                code: Some("unsupported".to_owned()),
                ..Refused::default()
            };
            return Err(refused.error());
        }
        let (method, params) = addon_call(call)?;
        let answered: AddonAnswer = self.call(&method, &params)?;
        Ok((answered.answer).map_or_else(|| "null".to_owned(), |answer| answer.get().to_owned()))
    }

    /// The server's snapshot, as it writes it to iCloud.
    pub(crate) fn companion_snapshot(&mut self) -> io::Result<Snapshot> {
        let json = self.companion(&PhoneCall::Snapshot)?;
        (Snapshot::from_json(&json).map(ids::own_only)).ok_or_else(|| invalid("not a snapshot"))
    }

    /// The thread record of agent session `session`, as it writes it to iCloud.
    pub(crate) fn companion_thread(&mut self, session: &str) -> io::Result<String> {
        self.companion(&PhoneCall::Thread {
            session: session.to_owned(),
        })
    }

    /// Has the server carry out `command`, answered as its receipt and detail would, waiting as long as
    /// [`patience`] gives it.
    pub(crate) fn companion_command(&mut self, command: &Command) -> io::Result<Answered> {
        self.stream.set_read_timeout(Some(patience(&command.action)))?;
        let json = self.companion(&PhoneCall::Command(command.clone()));
        // The answer counts also where the server ended the connection right after it.
        let _ = self.stream.set_read_timeout(Some(ASK));
        ide_companion::from_json(&json?).ok_or_else(|| invalid("not an answer"))
    }

    /// Sends the request `method` and waits for its result, while the server sends something at least as often as the
    /// stream's read timeout says ([`Awaited`]); what else comes in between is passed over.
    fn call<T: DeserializeOwned>(&mut self, method: &str, params: &Value) -> io::Result<T> {
        self.next += 1;
        let id = self.next;
        let body = serde_json::to_vec(&request(id, method, params))?;
        if (self.limits.message_bytes).is_some_and(|most| u64::try_from(body.len()).is_ok_and(|length| length > most)) {
            let refused = Refused {
                reason: "the message is larger than the server takes".to_owned(),
                code: Some("too_large".to_owned()),
                ..Refused::default()
            };
            return Err(refused.error());
        }
        ide_wire_net::write_frame(&mut self.stream, &body)?;
        self.stream.flush()?;
        let awaited = Awaited::on(&self.stream)?;
        loop {
            let body = (awaited.frame(MAX_FRAME)?)
                .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "the server hung up"))?;
            let came: Came = serde_json::from_slice(&body).map_err(invalid)?;
            if came.method.is_some() {
                continue;
            }
            match (came.error, came.result) {
                // A refusal without an id is one of a frame the server could not read, and only one is under way.
                (Some(problem), _) if came.id == id || came.id.is_null() => return Err(Refused::from(problem).error()),
                (None, Some(result)) if came.id == id => return serde_json::from_str(result.get()).map_err(invalid),
                _ => {}
            }
        }
    }
}

/// A request of JSON-RPC 2.0, the envelope of `ide-wire`.
fn request(id: i64, method: &str, params: &Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

/// What introduces the app at `version` and says what it reads; of capabilities only the heartbeat, so a server
/// sends nothing of its own accord and nothing in pieces.
fn hello(version: &str) -> Value {
    json!({
        "kind": "phone",
        "version": version,
        "protocols": { "oldest": OLDEST_PROTOCOL, "newest": PROTOCOL },
        "capabilities": [HEARTBEAT],
        "limits": { "message_bytes": MAX_FRAME },
    })
}

/// The method and params of `call`, one of the add-on for the iPhone.
fn addon_call(call: &PhoneCall) -> io::Result<(String, Value)> {
    let mut call = serde_json::to_value(call)?;
    let method = format!("{PHONE}/{}", call["method"].as_str().unwrap_or_default());
    let params = match call["params"].take() {
        Value::Null => json!({}),
        params => params,
    };
    Ok((method, params))
}

/// Where the connections to `server` find its credentials, and keep the new ones they move to.
#[cfg(target_os = "ios")]
fn kept(server: &Server) -> impl Keyring {
    keychain::Kept(server.fingerprint())
}

#[cfg(not(target_os = "ios"))]
fn kept(server: &Server) -> impl Keyring {
    known::Fixed(server.credentials.clone())
}

/// Seconds since 1970.
fn seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// The servers the iPhone paired with; an error while the keychain does not tell.
#[cfg(target_os = "ios")]
pub(crate) fn saved() -> io::Result<Vec<Server>> {
    keychain::load().inspect_err(|why| eprintln!("companion: the paired servers cannot be read: {why}"))
}

/// What the records Macs and iPhones leave for each other in iCloud came to.
#[cfg(target_os = "ios")]
#[derive(Default)]
pub(crate) struct Granted {
    /// A server came that the iPhone did not know, or let it in no more.
    pub(crate) new: bool,
    /// The record and the text of this iPhone's own key to write there, where what is there is out of date.
    pub(crate) notice: Option<(String, String)>,
}

/// Takes the servers of `records`, the names and texts of all there are, into the keychain of this iPhone, which calls
/// itself `name`.
#[cfg(target_os = "ios")]
pub(crate) fn take_grants(records: &[(String, String)], name: &str) -> Granted {
    let now = seconds();
    let refused = routes().all_refused();
    let identity = match keychain::identity(now, &refused) {
        Ok(identity) => identity,
        Err(why) => {
            eprintln!("companion: this iPhone's key cannot be kept: {why}");
            return Granted::default();
        }
    };
    change_ids(|ids| ids.with_records(records));
    let grants: Vec<&str> = records.iter().map(|(_, text)| text.as_str()).collect();
    let new =
        keychain::change(|servers| known::with_grants(servers, &grants, &identity, &refused)).unwrap_or_else(|why| {
            eprintln!("companion: cannot keep the servers a Mac handed on: {why}");
            false
        });
    let record = identity.record();
    // A keychain that cannot be read would have the notice say the iPhone knows no server.
    let servers = keychain::load().ok();
    routes().own = identity.standing(&grants, servers.as_deref().unwrap_or_default());
    let notice = servers.and_then(|servers| {
        let there = (records.iter())
            .find(|(name, _)| *name == record)
            .and_then(|(_, text)| ide_companion::from_json(text));
        identity
            .notice(name, &servers, &refused, now)
            .filter(|notice| identity::is_news(notice, there.as_ref()))
    });
    Granted {
        new,
        notice: notice.map(|notice| (record, ide_companion::to_json(&notice))),
    }
}

/// Takes in which Macs write to iCloud by `snapshots`, the names of their records: all there are, or with `more` some.
#[cfg(target_os = "ios")]
pub(crate) fn published<'a>(snapshots: impl Iterator<Item = &'a str>, more: bool) {
    change_ids(|ids| ids.with_macs(snapshots, more));
}

/// Keeps what `change` makes of what iCloud says of the servers' ids, and takes from a server those of another.
#[cfg(target_os = "ios")]
fn change_ids(change: impl FnOnce(&Ids) -> Ids) {
    let changed = keychain::change_ids(change).and_then(|changed| match changed {
        Some(ids) => {
            routes().keep(|server, prefix| ids.leaves(server, Some(prefix)));
            keychain::change(|servers| ids.without_others(servers)).map(drop)
        }
        None => Ok(()),
    });
    if let Err(why) = changed {
        eprintln!("companion: cannot keep which ids are whose: {why}");
    }
}

#[cfg(target_os = "ios")]
fn known_ids() -> io::Result<Ids> {
    keychain::ids()
}

#[cfg(not(target_os = "ios"))]
#[expect(clippy::unnecessary_wraps, reason = "the iPhone's keychain may fail")]
fn known_ids() -> io::Result<Ids> {
    Ok(Ids::default())
}

/// How this iPhone stands with the user's Macs, as the records in iCloud said last; `None` before they were read.
#[cfg(target_os = "ios")]
pub(crate) fn standing() -> Option<identity::Standing> {
    routes().own.clone()
}

/// The paired servers as the direct reads found them.
static ROUTES: std::sync::Mutex<Routes> = std::sync::Mutex::new(Routes::new());

fn routes() -> std::sync::MutexGuard<'static, Routes> {
    rounds::lock(&ROUTES)
}

/// The paired server whose ids start with `prefix`, if it answered when it was last tried.
pub(crate) fn route(prefix: &str) -> Option<Server> {
    routes().route(prefix).cloned()
}

/// Whether `server` answered when it was last tried.
pub(crate) fn connected(server: &Server) -> bool {
    routes().connected(server)
}

/// Whether no paired server with the ids `prefix` answers, rather than that it was not tried yet.
pub(crate) fn silent(prefix: &str) -> bool {
    routes().silent(prefix)
}

/// Whether a paired server with the ids `prefix` may still turn out to answer, as not all were tried since launch.
pub(crate) fn undecided(prefix: &str) -> bool {
    routes().undecided(prefix)
}

/// Remembers that `server` answered at `address` with `snapshot` outside a read of all servers, `servers`; an error
/// when it says it is another one of them.
pub(crate) fn answered(servers: &[Server], server: &Server, address: &str, snapshot: &Snapshot) -> io::Result<()> {
    if let Some(prefix) = snapshot.prefix() {
        claimed(servers, server, address, &prefix)?;
        let mut routes = routes();
        routes.note_kind(snapshot, server.fingerprint());
        routes.answered(prefix, server);
    }
    Ok(())
}

/// Binds the ids' `prefix` to `server`, which answered at `address`; an error when it is another one's of `servers`
/// (E465), which a Mac's hand-over says before anyone else.
fn claimed(servers: &[Server], server: &Server, address: &str, prefix: &str) -> io::Result<()> {
    let ids = known_ids()?;
    let may = |holders: &mut dyn Iterator<Item = &Server>| ids.may_use(holders, server, address, prefix);
    if !routes().bind(prefix, server, servers, may) {
        eprintln!("companion: {} answers under another server's ids", server.name);
        return Err(invalid("the server answers under another one's ids"));
    }
    if ids.are_read() {
        keep_prefix(server, prefix);
    }
    Ok(())
}

#[cfg(target_os = "ios")]
fn keep_prefix(server: &Server, prefix: &str) {
    if server.prefix.as_deref() == Some(prefix) {
        return;
    }
    if let Err(why) = keychain::change(|servers| known::with_prefix(servers, server.fingerprint(), prefix)) {
        eprintln!("companion: cannot keep the server's ids: {why}");
    }
}

#[cfg(not(target_os = "ios"))]
fn keep_prefix(_server: &Server, _prefix: &str) {}

/// The record name iCloud keeps the snapshot of the server with ids starting `prefix` under.
fn record(prefix: &str) -> String {
    format!("mac-{prefix}")
}

/// What `snapshot` reads as from iCloud, read now: its ids' prefix names its record, so the same server read both
/// ways is one entry.
pub(crate) fn publication(server: &Server, snapshot: Snapshot, now: f64) -> (Option<String>, Publication) {
    let prefix = snapshot.prefix();
    let record = (prefix.as_deref()).map_or_else(|| format!("direct-{}", server.fingerprint().to_hex()), record);
    let publication = Publication {
        record,
        modified: now,
        snapshot,
    };
    (prefix, publication)
}

/// Reads `servers`, all the paired ones, side by side and tells `heard` each outcome as it comes; `now` is the time in
/// seconds since 1970.
pub(crate) fn read_all(servers: &[Server], version: &str, now: impl Fn() -> f64 + Sync, heard: impl Fn(Heard) + Sync) {
    let read = |server: &Server| {
        let at = now();
        let read = pool::with(server, version, |connection| {
            measure(connection);
            let snapshot = read_one(server, connection)?;
            if let Some(prefix) = snapshot.prefix() {
                claimed(servers, server, &connection.address, &prefix)?;
            }
            Ok(snapshot)
        });
        Some(publication(server, read.ok()?, at))
    };
    rounds::read(&ROUTES, servers, &read, &heard);
}

/// Measures this iPhone's clock against the server's when a measure is due (E422).
#[cfg(target_os = "ios")]
fn measure(connection: &mut Connection) {
    let before = crate::clock::start();
    if !crate::clock::due(before) {
        return;
    }
    if let Ok(status) = connection.status() {
        crate::clock::measured(before, status.now_ms as f64);
    }
}

#[cfg(not(target_os = "ios"))]
fn measure(_connection: &mut Connection) {}

/// The snapshot of `server` on `connection`; of one without the add-on for the iPhone only its terminals.
fn read_one(server: &Server, connection: &mut Connection) -> io::Result<Snapshot> {
    if connection.can.can(PHONE) {
        return connection.companion_snapshot();
    }
    let status = connection.status()?;
    Ok(snapshot(&server.name, &status, &connection.terminals()?))
}

/// Whether `error` is a server's refusal of a command it does not know.
pub(crate) fn too_old(error: &io::Error) -> bool {
    Refused::of(error).is_some_and(|refused| refused.code.as_deref() == Some(UNKNOWN_COMMAND))
}

/// The code of a refusal that says nothing beyond its words, as `ide_wire::refusal::FAILED`.
const FAILED: &str = "failed";

/// The words of a server's refusal that no other way or try changes.
pub(crate) fn refused_for_good(error: &io::Error) -> Option<&str> {
    let refused = Refused::of(error)
        .filter(|refused| refused.code.as_deref().is_some_and(|code| code != FAILED) && !refused.passing)?;
    Some(&refused.reason)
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
/// with [`LISTED`] so they never meet those of a snapshot from iCloud.
pub(crate) fn snapshot(server: &str, status: &Status, terminals: &[Terminal]) -> Snapshot {
    let mut folders: BTreeMap<&Path, Vec<Session>> = BTreeMap::new();
    for terminal in terminals {
        let title = if terminal.title.is_empty() {
            terminal.name.clone().unwrap_or_else(|| folder_name(&terminal.cwd))
        } else {
            terminal.title.clone()
        };
        folders.entry(&terminal.cwd).or_default().push(Session {
            id: format!("{LISTED}{}:t{}", status.instance, terminal.id),
            workspace: workspace_id(status, &terminal.cwd),
            kind: Kind::Terminal,
            title,
            detail: terminal.front.clone().unwrap_or_default(),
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
    format!("{LISTED}{}:{}", status.instance, folder.display())
}

fn folder_name(folder: &Path) -> String {
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests;
