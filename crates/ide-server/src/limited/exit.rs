//! The one way out of a limited session (docs/phase-42.md, E651): requests for answers of the session's model, which
//! the server sends on to that model's address with the key the agent never sees. Everything else is refused.

mod http;
mod request;
#[cfg(test)]
mod tests;
mod tokens;
pub(crate) mod tunnel;

use std::io::{self, Read};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use ide_core::{LockRepairing, diag};
use ide_net::{Net, Outward, Reaches};
use serde_json::json;

use crate::models::Access;
use http::{Line, Stream, Unread};
pub(crate) use request::{Dialect, Only};
use tokens::Meter;

/// How long a caller may take to say what it wants, and to send the rest.
const HEAD: Duration = Duration::from_secs(5);
const BODY: Duration = Duration::from_secs(30);
/// How long the agent may leave an answer unread.
const WRITING: Duration = Duration::from_secs(60);
/// The longest silence of a provider, which a local one keeps while it loads its model.
const SILENCE: Duration = Duration::from_secs(300);
/// The most connections at once.
const CONNECTIONS: usize = 16;
const ANSWER: u64 = 64 * 1024 * 1024;
const FAILURE: u64 = 64 * 1024;

/// How much a session may ask of its model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Allowance {
    pub(crate) requests: u32,
    /// Those read and written; the request that passes it is still answered.
    pub(crate) tokens: u64,
}

/// What a session has asked of its model so far.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Spent {
    pub(crate) requests: u32,
    pub(crate) input: u64,
    pub(crate) output: u64,
    /// Requests of which the provider did not say what they took.
    pub(crate) uncounted: u32,
}

/// Why the last request of a session got no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fault {
    /// The allowance is used up, which stays so.
    Allowance,
    /// The provider answered with this status.
    Provider(u16),
    /// The provider sent the request elsewhere.
    Redirect,
    Unreachable,
    /// The agent asked for what this session does not give.
    Refused(&'static str),
}

/// Where the exit listens for the hull.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Door {
    Socket(PathBuf),
    Port(u16),
}

/// The exit of one session, open until it is dropped.
pub(crate) struct Exit {
    door: Door,
    shared: Arc<Shared>,
}

struct Shared {
    access: Access,
    dialect: Dialect,
    /// The only tools the model hears of, where the session has none but the server's.
    only: Option<Only>,
    allowance: Allowance,
    /// What the agent takes for its API key.
    secret: String,
    outward: Outward,
    closed: AtomicBool,
    connections: AtomicUsize,
    account: Mutex<Account>,
}

#[derive(Default)]
struct Account {
    spent: Spent,
    fault: Option<Fault>,
}

impl Exit {
    /// Opens the exit to the model of `access` on a new socket at `socket`, or on a free port of the loopback address
    /// where there is none. Only who shows `secret` in place of an API key gets through.
    pub(crate) fn open(
        access: Access,
        (dialect, only): (Dialect, Option<Only>),
        allowance: Allowance,
        secret: String,
        socket: Option<&Path>,
    ) -> io::Result<Exit> {
        if secret.is_empty() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let shared = Arc::new(Shared {
            access,
            dialect,
            only,
            allowance,
            secret,
            outward: Outward::new("agent", Reaches::Anywhere, SILENCE),
            closed: AtomicBool::new(false),
            connections: AtomicUsize::new(0),
            account: Mutex::default(),
        });
        let accepting = Arc::clone(&shared);
        let door = if let Some(path) = socket {
            let listener = UnixListener::bind(path)?;
            spawn(move || accept(&accepting, || listener.accept().map(|(line, _)| line)))?;
            Door::Socket(path.to_path_buf())
        } else {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
            let port = listener.local_addr()?.port();
            spawn(move || accept(&accepting, || listener.accept().map(|(line, _)| line)))?;
            Door::Port(port)
        };
        Ok(Exit { door, shared })
    }

    pub(crate) fn door(&self) -> &Door {
        &self.door
    }

    pub(crate) fn spent(&self) -> Spent {
        self.shared.account().spent
    }

    pub(crate) fn fault(&self) -> Option<Fault> {
        self.shared.account().fault
    }
}

impl Drop for Exit {
    fn drop(&mut self) {
        self.shared.closed.store(true, Ordering::SeqCst);
        self.shared.outward.close();
        unblock(&self.door);
    }
}

/// Has the listener at `door` look whether it is closed; where no connection comes about, it is gone already.
fn unblock(door: &Door) {
    match door {
        Door::Socket(path) => drop(UnixStream::connect(path)),
        Door::Port(port) => drop(TcpStream::connect((Ipv4Addr::LOCALHOST, *port))),
    }
}

/// What answers the connections of a session.
trait Serves: Send + Sync + 'static {
    fn closed(&self) -> &AtomicBool;
    /// How many are served now.
    fn connections(&self) -> &AtomicUsize;
    fn serve(&self, line: &mut impl Line) -> io::Result<()>;
}

fn spawn(work: impl FnOnce() + Send + 'static) -> io::Result<()> {
    let thread = std::thread::Builder::new().name("model-exit".into());
    thread.spawn(work).map(drop)
}

fn accept<L: Line, S: Serves>(shared: &Arc<S>, mut next: impl FnMut() -> io::Result<L>) {
    while !shared.closed().load(Ordering::SeqCst) {
        let line = match next() {
            Ok(line) => line,
            Err(error) => {
                diag::report("a connection to a model's exit", error);
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        let Some(place) = Place::taken(shared) else {
            continue;
        };
        let served = spawn(move || {
            let mut line = line;
            // Who went away in the middle of its request or its answer needs to be told nothing.
            let _gone = place.0.serve(&mut line);
        });
        if let Err(error) = served {
            diag::report("serving a model's exit", error);
        }
    }
}

/// One of the connections served at once, free again when dropped.
struct Place<S: Serves>(Arc<S>);

impl<S: Serves> Place<S> {
    fn taken(shared: &Arc<S>) -> Option<Place<S>> {
        let before = shared.connections().fetch_add(1, Ordering::SeqCst);
        let place = Place(Arc::clone(shared));
        (before < CONNECTIONS).then_some(place)
    }
}

impl<S: Serves> Drop for Place<S> {
    fn drop(&mut self) {
        self.0.connections().fetch_sub(1, Ordering::SeqCst);
    }
}

impl Serves for Shared {
    fn closed(&self) -> &AtomicBool {
        &self.closed
    }

    fn connections(&self) -> &AtomicUsize {
        &self.connections
    }

    fn serve(&self, line: &mut impl Line) -> io::Result<()> {
        line.wait_writing(WRITING)?;
        let mut head = match http::head(line, Instant::now() + HEAD) {
            Ok(head) => head,
            Err(unread) => return refuse_unread(line, &unread),
        };
        if !self.knows(&head) {
            return refuse(line, 403, "this is not the session's secret");
        }
        let body = match http::body(line, &mut head, Instant::now() + BODY) {
            Ok(body) => body,
            Err(unread) => return refuse_unread(line, &unread),
        };
        match (head.method.as_str(), head.path.as_str()) {
            // The session has one model, so nobody has to be asked.
            ("GET", "/v1/models") => {
                let model = json!({"id": self.access.model, "object": "model"});
                let list = json!({"object": "list", "data": [model]});
                http::answer(line, 200, "application/json", list.to_string().as_bytes())
            }
            ("POST", path) if path == self.dialect.path() => self.ask(line, &head, &body),
            _ => refuse(line, 403, "this session reaches nothing but its model"),
        }
    }
}

impl Shared {
    fn account(&self) -> MutexGuard<'_, Account> {
        self.account.lock_repairing("the account of a model's exit", |_| {})
    }

    /// Whether the caller shows the session's secret where an agent puts its API key.
    fn knows(&self, head: &http::Head) -> bool {
        let bearer = head
            .all("authorization")
            .filter_map(|value| value.strip_prefix("Bearer "));
        let mut shown = head.all("x-api-key").chain(bearer);
        shown.any(|shown| same(shown.as_bytes(), self.secret.as_bytes()))
    }

    fn ask(&self, line: &mut impl Line, head: &http::Head, body: &[u8]) -> io::Result<()> {
        let body = match request::fitted(body, self.dialect, &self.access.model, self.only.as_ref()) {
            Ok(body) => body,
            Err(why) => {
                self.fail(Fault::Refused(why));
                return refuse(line, 403, why);
            }
        };
        if !self.admit() {
            return refuse(line, 403, "this session has used up what it may ask of its model");
        }
        let request = ide_net::Request {
            method: "POST",
            url: &self.dialect.url(&self.access.endpoint.base_url),
            headers: &self.headers(head),
            body: &body,
        };
        let reply = match self.outward.once(&request) {
            Ok(reply) => reply,
            Err(error) => {
                self.uncounted();
                self.fail(Fault::Unreachable);
                diag::report("asking a limited session's model", error);
                return refuse(line, 502, "the model does not answer");
            }
        };
        match reply.status {
            200..=299 => self.pass_on(line, reply),
            300..=399 => {
                self.uncounted();
                self.fail(Fault::Redirect);
                refuse(line, 502, "the model's address leads elsewhere")
            }
            status => {
                self.uncounted();
                self.fail(Fault::Provider(status));
                self.pass_failure(line, reply)
            }
        }
    }

    /// Counts one more request, unless the allowance is used up.
    fn admit(&self) -> bool {
        let mut account = self.account();
        let spent = &mut account.spent;
        let tokens = spent.input.saturating_add(spent.output);
        let admitted = spent.requests < self.allowance.requests && tokens < self.allowance.tokens;
        if admitted {
            spent.requests += 1;
        } else {
            account.fault = Some(Fault::Allowance);
        }
        admitted
    }

    fn uncounted(&self) {
        self.account().spent.uncounted += 1;
    }

    fn fail(&self, fault: Fault) {
        let mut account = self.account();
        if account.fault != Some(Fault::Allowance) {
            account.fault = Some(fault);
        }
    }

    /// The headers of a request to the provider: the key, and of the agent's own only what names the protocol.
    fn headers(&self, head: &http::Head) -> Vec<(String, String)> {
        let mut headers = vec![("content-type".to_owned(), "application/json".to_owned())];
        let key = self.access.key.as_ref().map(ide_agent::ApiKey::expose);
        let bearer = key.map(|key| ("authorization".to_owned(), format!("Bearer {key}")));
        if self.dialect != Dialect::Messages {
            headers.extend(bearer);
            return headers;
        }
        let is_plain = |value: &&str| value.len() <= 2000 && value.bytes().all(is_of_a_version);
        let version = head.all("anthropic-version").find(is_plain).unwrap_or("2023-06-01");
        headers.push(("anthropic-version".to_owned(), version.to_owned()));
        let betas = head.all("anthropic-beta").find(is_plain);
        headers.extend(betas.map(|betas| ("anthropic-beta".to_owned(), betas.to_owned())));
        headers.extend(key.map(|key| ("x-api-key".to_owned(), key.to_owned())));
        if !self.access.endpoint.is_first_party() {
            headers.extend(bearer);
        }
        headers
    }

    fn pass_on(&self, line: &mut impl Line, reply: ide_net::Reply) -> io::Result<()> {
        let events = (reply.header("content-type")).is_some_and(|kind| kind.starts_with("text/event-stream"));
        let kind = if events {
            "text/event-stream"
        } else {
            "application/json"
        };
        let mut meter = Meter::new(events);
        let mut to = match Stream::begin(line, kind) {
            Ok(to) => to,
            Err(gone) => {
                self.uncounted();
                return Err(gone);
            }
        };
        let passed = self.pass_body(reply.body, &mut to, &mut meter);
        // Before the end is sent, as the agent may ask again at once.
        self.count(meter, passed.is_ok());
        passed?;
        to.end()
    }

    fn pass_body(&self, body: impl Read, to: &mut Stream<'_, impl Line>, meter: &mut Meter) -> io::Result<()> {
        let mut from = body.take(ANSWER);
        let mut buffer = vec![0_u8; 16 * 1024];
        loop {
            let read = match from.read(&mut buffer) {
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    self.fail(Fault::Unreachable);
                    return Err(error);
                }
            };
            let part = buffer.get(..read).unwrap_or_default();
            if part.is_empty() {
                // Shutting the connection down reads like the end of the answer.
                if self.closed.load(Ordering::SeqCst) {
                    return Err(io::ErrorKind::ConnectionAborted.into());
                }
                let is_whole = from.limit() > 0;
                return is_whole.then_some(()).ok_or_else(|| io::ErrorKind::FileTooLarge.into());
            }
            meter.hear(part);
            to.send(part)?;
        }
    }

    fn count(&self, meter: Meter, is_whole: bool) {
        let mut account = self.account();
        let spent = &mut account.spent;
        match meter.total() {
            Some(tokens) => {
                spent.input = spent.input.saturating_add(tokens.input);
                spent.output = spent.output.saturating_add(tokens.output);
            }
            None => spent.uncounted += 1,
        }
        if is_whole && account.fault != Some(Fault::Allowance) {
            account.fault = None;
        }
    }

    /// Passes on what a provider says is wrong, but not of a key, of which some repeat a part.
    fn pass_failure(&self, line: &mut impl Line, reply: ide_net::Reply) -> io::Result<()> {
        let status = reply.status;
        let mut said = Vec::new();
        let read = reply.body.take(FAILURE).read_to_end(&mut said);
        const WHY: &str = "the model's provider refused the request";
        let said = match (read, serde_json::from_slice::<serde_json::Value>(&said)) {
            // Written anew, as an escaped letter could hide the key.
            (Ok(_), Ok(said)) => said.to_string(),
            _ => return refuse(line, status, WHY),
        };
        let key = self.access.key.as_ref().map(ide_agent::ApiKey::expose);
        if matches!(status, 401 | 403) || key.is_some_and(|key| said.contains(key)) {
            return refuse(line, status, WHY);
        }
        http::answer(line, status, "application/json", said.as_bytes())
    }
}

fn is_of_a_version(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"-_., ".contains(&byte)
}

/// Whether two texts are the same, in a time that tells only their lengths.
fn same(one: &[u8], other: &[u8]) -> bool {
    let differing = (one.iter().zip(other)).fold(0_u8, |found, (a, b)| std::hint::black_box(found | (a ^ b)));
    one.len() == other.len() && differing == 0
}

fn refuse(line: &mut impl Line, status: u16, why: &str) -> io::Result<()> {
    let error = json!({"type": "error", "error": {"type": "permission_error", "message": why}});
    http::answer(line, status, "application/json", error.to_string().as_bytes())
}

fn refuse_unread(line: &mut impl Line, unread: &Unread) -> io::Result<()> {
    match unread {
        Unread::Status(status, why) => refuse(line, *status, why),
        Unread::Gone => Ok(()),
    }
}
