//! A running `opencode serve --stdio`: the process the supervisor started, its address and password, the requests
//! the session sends, the event stream it reads and the thread the events fill.
//!
//! Requests and the stream run on threads of their own; the methods only start a request or take a short lock, so
//! the UI never waits for OpenCode.

mod answer;
mod children;
mod command;
mod events;
mod lists;
mod manage;
mod open;
mod reply;
mod resync;
#[cfg(test)]
mod stub;

use std::collections::HashMap;
use std::io::BufReader;
use std::net::{Shutdown, TcpStream};
use std::path::PathBuf;
use std::process::{ChildStdin, ChildStdout};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ide_agent_core::{Acceptance, AgentError, AgentSession, Core, Done, Prompts};
use ide_core::LockIgnoringPoison;
use ide_process::framing::{self, Line};
use ide_process::{ProcessId, Supervisor};
use ide_thread::{ErrorKind, Status, Thread, Update, UserMessage};
use serde_json::{Value, json};

use crate::capabilities::Capabilities;
use crate::http::{Endpoint, HttpError, READ_TIMEOUT, Response, encode};
use crate::launch::{Launch, Secret};
use crate::mapping::Mapper;
use crate::requests::{AskKind, Offer};
use crate::version::Version;

pub use ide_agent_core::Choice;
pub use reply::Reply;
pub(crate) use reply::{raw, unit};

/// The longest line of the server's standard output read; a longer one is dropped.
const STDOUT_LINE_LIMIT: usize = 64 * 1024;

/// How long a call that answers only once its work is done may take, such as generating text or updating plugins.
const SLOW_CALL: Duration = Duration::from_secs(600);

/// What a session tells the UI, on one of the session's threads: never `RemoteControl`, `Login` or `McpLogin`.
/// `McpChanged` names an MCP server whose state changed, which `Session::mcp_servers` tells; after `StreamGap` the
/// thread may lag behind the server until `Session::resync`.
pub type Event = ide_agent_core::Event<SessionError>;

/// An answer of the server with an error status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerError {
    pub status: u16,
    /// The error's `_tag`, such as `SessionNotFoundError`.
    pub tag: Option<String>,
    pub message: String,
}

impl ServerError {
    pub(crate) fn from_response(response: &Response) -> ServerError {
        let body = response.json().unwrap_or(Value::Null);
        let text = |name: &str| body.get(name).and_then(Value::as_str).map(str::to_string);
        ServerError {
            status: response.status,
            tag: text("_tag"),
            message: text("message").unwrap_or_else(|| String::from_utf8_lossy(&response.body).trim().to_string()),
        }
    }
}

impl std::fmt::Display for ServerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (&self.tag, self.message.is_empty()) {
            (_, false) => write!(f, "{} ({})", self.message, self.status),
            (Some(tag), true) => write!(f, "{tag} ({})", self.status),
            (None, true) => write!(f, "HTTP {}", self.status),
        }
    }
}

/// Why a session cannot do what was asked.
#[derive(Debug, Clone, PartialEq)]
pub enum SessionError {
    NotFound(PathBuf),
    /// The process did not start or named no address.
    Start(String),
    /// The installed OpenCode is older than this build was tested against, or its version could not be read; the
    /// UI falls back to `opencode acp`.
    Unsupported {
        /// What `opencode --version` named.
        found: Option<Version>,
        /// The oldest release tested.
        tested: Version,
    },
    /// No provider offers a model, so no turn can run before one is connected.
    SignIn,
    /// The request did not reach the server or its answer was not HTTP.
    Http(HttpError),
    Server(ServerError),
    /// The server's answer has another shape than the schema describes.
    Malformed(String),
    /// No request with this id waits for this kind of answer.
    UnknownRequest(String),
    /// The session has no setting, agent or option with this id.
    UnknownOption(String),
    /// A turn is being started, and a message can follow once it runs; or a turn runs, which a command waits for.
    Busy,
    Timeout,
    /// The session has ended or has not opened yet.
    Closed,
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SessionError::NotFound(path) => write!(f, "{} is not there", path.display()),
            SessionError::Start(why) => write!(f, "opencode did not start: {why}"),
            SessionError::Unsupported {
                found: Some(found),
                tested,
            } => write!(f, "opencode {found} is older than {tested}"),
            SessionError::Unsupported { found: None, .. } => f.write_str("the version of opencode is unknown"),
            SessionError::SignIn => f.write_str("opencode has no provider with a model"),
            SessionError::Http(error) => write!(f, "{error}"),
            SessionError::Server(error) => write!(f, "{error}"),
            SessionError::Malformed(why) => write!(f, "opencode answered unexpectedly: {why}"),
            SessionError::UnknownRequest(id) => write!(f, "no request {id} waits for this answer"),
            SessionError::UnknownOption(id) => write!(f, "opencode has no setting {id}"),
            SessionError::Busy => f.write_str("a turn is starting"),
            SessionError::Timeout => f.write_str("opencode did not answer in time"),
            SessionError::Closed => f.write_str("the session has ended"),
        }
    }
}

impl std::error::Error for SessionError {}

impl SessionError {
    /// Whether the installed OpenCode lacks what was asked: a release older than the tested one, or a route the
    /// server does not have, which it answers with 404 or 405 and no error of its own (Effect's `RouteNotFound`).
    pub fn unsupported(&self) -> bool {
        match self {
            SessionError::Unsupported { .. } => true,
            SessionError::Server(error) => {
                error.status == 405
                    || (error.status == 404 && error.tag.as_deref().is_none_or(|tag| tag == "RouteNotFound"))
            }
            _ => false,
        }
    }
}

impl ide_core::explain::Explain for SessionError {
    fn explain(&self) -> String {
        use splat_i18n::{t, tf};
        match self {
            SessionError::SignIn => {
                t("OpenCode hat noch kein Modell. Verbinde einen Anbieter mit „opencode auth login“ im Terminal.")
                    .to_string()
            }
            SessionError::Unsupported { tested, .. } => {
                tf("Diese Version von OpenCode ist älter als {}.", &[&tested.to_string()])
            }
            other => tf("OpenCode: {}", &[&other.to_string()]),
        }
    }
}

impl ide_agent_core::Failure for SessionError {
    fn kind(&self) -> ide_agent_core::FailureKind {
        use ide_agent_core::FailureKind;
        match self {
            SessionError::NotFound(_) => FailureKind::NotFound,
            SessionError::Start(why) => FailureKind::Start(why.clone()),
            SessionError::Unsupported { .. } => FailureKind::Unsupported,
            SessionError::SignIn => FailureKind::SignIn(None),
            _ => FailureKind::Other,
        }
    }

    fn error_kind(&self) -> ide_agent_core::ErrorKind {
        use ide_agent_core::ErrorKind;
        match self {
            SessionError::Busy => ErrorKind::Busy,
            SessionError::Closed => ErrorKind::Closed,
            SessionError::Timeout => ErrorKind::Timeout,
            SessionError::Server(_) => ErrorKind::Refused,
            _ => ErrorKind::Failed,
        }
    }
}

ide_agent_core::from_start_error!(SessionError);

type After = Box<dyn FnOnce(&Result<Value, SessionError>, &Arc<Shared>) + Send>;
/// What a request's thread hands its answer to: the `After` and the reply's sender, taken once.
type Handoff = Arc<Mutex<Option<(Option<After>, Sender<Result<Value, SessionError>>)>>>;

struct State {
    mapper: Mapper,
    thread: Arc<Thread>,
    caps: Capabilities,
    /// OpenCode's id of the session, once it is open.
    session_id: Option<String>,
    /// The requests that wait for the user, by OpenCode's id.
    asks: HashMap<String, Offer>,
    /// The sessions the session's subagents run in, with the name the requests they ask show.
    children: HashMap<String, String>,
    /// A prompt went out and has no answer yet.
    starting: bool,
    /// The user stopped a turn the server had not begun yet.
    interrupt: bool,
    /// The key of a command's user message that waits for OpenCode's id of it, which the event stream names.
    command: Option<String>,
    prompts: Prompts,
}

ide_agent_core::session_state!(State);

struct Shared {
    core: Core<State, SessionError>,
    launch: Launch,
    password: Secret,
    endpoint: Mutex<Option<Endpoint>>,
    stdin: Mutex<Option<ChildStdin>>,
    stream: Mutex<Option<TcpStream>>,
}

/// A running OpenCode session; clones share it. It runs until `stop`, the supervisor ends it or the server exits.
#[derive(Clone)]
pub struct Session {
    shared: Arc<Shared>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock_ignoring_poison()
}

/// The address a line of the server's standard output names, `{"url":"http://127.0.0.1:<port>"}`.
fn address_line(line: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(line.trim_ascii()).ok()?;
    value.get("url").and_then(Value::as_str).map(str::to_string)
}

impl Shared {
    fn endpoint(&self) -> Result<Endpoint, SessionError> {
        lock(&self.endpoint).clone().ok_or(SessionError::Closed)
    }

    /// The `location` query of the project folder, which the location-scoped operations take.
    fn location(&self) -> String {
        format!("location%5Bdirectory%5D={}", encode(&self.launch.cwd.to_string_lossy()))
    }

    /// The path of the session's own operation `rest`, such as `/prompt`.
    fn session_path(&self, rest: &str) -> Result<String, SessionError> {
        if self.core.is_ended() {
            return Err(SessionError::Closed);
        }
        let id = self.core.state().session_id.clone().ok_or(SessionError::Closed)?;
        Ok(format!("/api/session/{}{rest}", encode(&id)))
    }

    /// The path `rest` of a request asked by the session's subagent in the session `child`, or by the session itself.
    fn request_path(&self, child: Option<&str>, rest: &str) -> Result<String, SessionError> {
        match child {
            Some(_) if self.core.is_ended() => Err(SessionError::Closed),
            Some(id) => Ok(format!("/api/session/{}{rest}", encode(id))),
            None => self.session_path(rest),
        }
    }

    /// Sends a request on the calling thread and waits for its answer.
    fn request_now(&self, method: &str, target: &str, body: Option<&Value>) -> Result<Value, SessionError> {
        self.request_within(method, target, body, READ_TIMEOUT)
    }

    /// [`Shared::request_now`], waiting up to `timeout` for the answer.
    fn request_within(
        &self,
        method: &str,
        target: &str,
        body: Option<&Value>,
        timeout: Duration,
    ) -> Result<Value, SessionError> {
        if self.core.is_ended() {
            return Err(SessionError::Closed);
        }
        let response = self
            .endpoint()?
            .request(method, target, body, timeout)
            .map_err(SessionError::Http)?;
        if !response.is_success() {
            return Err(SessionError::Server(ServerError::from_response(&response)));
        }
        response.json().map_err(|e| SessionError::Malformed(e.to_string()))
    }

    /// Sends a request on a thread of its own; `after` sees the answer there before the reply does.
    fn call<T>(
        self: &Arc<Self>,
        method: &'static str,
        target: String,
        body: Option<Value>,
        after: Option<After>,
        read: reply::Read<T>,
    ) -> Reply<T> {
        self.call_within(method, target, body, after, read, READ_TIMEOUT)
    }

    /// [`Shared::call`] for a request that may take up to `timeout`.
    fn call_within<T>(
        self: &Arc<Self>,
        method: &'static str,
        target: String,
        body: Option<Value>,
        after: Option<After>,
        read: reply::Read<T>,
        timeout: Duration,
    ) -> Reply<T> {
        let (tx, reply) = Reply::channel_within(read, timeout);
        let slot: Handoff = Arc::new(Mutex::new(Some((after, tx))));
        let theirs = slot.clone();
        let shared = self.clone();
        let spawned = std::thread::Builder::new().name("opencode-call".into()).spawn(move || {
            let result = shared.request_within(method, &target, body.as_ref(), timeout);
            if let Some((after, tx)) = lock(&theirs).take() {
                if let Some(after) = after {
                    after(&result, &shared);
                }
                drop(tx.send(result));
            }
        });
        if let Err(error) = spawned
            && let Some((after, tx)) = lock(&slot).take()
        {
            let result = Err(SessionError::Start(error.to_string()));
            if let Some(after) = after {
                after(&result, self);
            }
            drop(tx.send(result));
        }
        reply
    }

    /// Asks the server to stop the session's turn; a refusal is told as a failure unless the session ends meanwhile.
    fn interrupt(self: &Arc<Self>) {
        if let Ok(path) = self.session_path("/interrupt") {
            let after: After = Box::new(|result, shared| {
                if let Err(error) = result
                    && !shared.core.is_ended()
                    && !shared.core.is_stopping()
                {
                    shared.core.fail(error.clone());
                }
            });
            drop(self.call("POST", path, None, Some(after), unit));
        }
    }

    /// Answers every open request as refused and withdraws its entry, and those the thread only shows; a compaction
    /// running outside a turn is no longer shown either.
    fn withdraw_asks(self: &Arc<Self>) {
        let (asks, mut updates) = {
            let mut state = self.core.state();
            let asks: Vec<(String, Offer)> = state.asks.drain().collect();
            (asks, state.mapper.set_compacting(false))
        };
        for (id, offer) in asks {
            let answer = match offer.kind {
                AskKind::Permission => self
                    .request_path(offer.session.as_deref(), &format!("/permission/{}/reply", encode(&id)))
                    .map(|p| ("POST", p, Some(json!({"decision": "reject"})))),
                AskKind::Form(_) => self
                    .request_path(offer.session.as_deref(), &format!("/form/{}", encode(&id)))
                    .map(|p| ("DELETE", p, None)),
            };
            if offer.sending.is_none()
                && let Ok((method, path, body)) = answer
            {
                drop(self.call(method, path, body, None, unit));
            }
            updates.push(crate::requests::withdrawn(offer));
        }
        updates.push(Update::WithdrawPreviews { lane: None });
        self.core.apply(updates);
    }

    /// Closes the server's input, which ends it, and the event stream.
    fn close(&self) {
        drop(lock(&self.stdin).take());
        if let Some(stream) = lock(&self.stream).take() {
            drop(stream.shutdown(Shutdown::Both));
        }
    }

    /// Reads the server's standard output: the line with its address, then whatever else until the process ends.
    fn read_stdout(self: Arc<Self>, stdout: ChildStdout, url: Sender<String>) {
        let mut reader = BufReader::new(stdout);
        let mut line = Vec::new();
        let mut url = Some(url);
        loop {
            match framing::read_line(&mut reader, &mut line, STDOUT_LINE_LIMIT) {
                Ok(Line::End) | Err(_) => break,
                Ok(Line::TooLong) => {}
                Ok(Line::Read) => {
                    if url.is_some()
                        && let Some(address) = address_line(&line)
                        && let Some(tx) = url.take()
                    {
                        drop(tx.send(address));
                    }
                }
            }
        }
        drop(url);
        self.finish();
    }

    /// The server is gone or was stopped.
    fn finish(&self) {
        if !self.core.begin_end() {
            return;
        }
        self.close();
        let mut withdrawn: Vec<Update> = {
            let mut state = self.core.state();
            let mut updates: Vec<Update> = state
                .asks
                .drain()
                .map(|(_, offer)| crate::requests::withdrawn(offer))
                .collect();
            updates.extend(state.mapper.set_compacting(false));
            updates
        };
        withdrawn.push(Update::WithdrawPreviews { lane: None });
        self.core.apply(withdrawn);
        self.core.tell_end(|state, ending| {
            if state.thread.status() == Status::Idle {
                return Vec::new();
            }
            let now = SystemTime::now();
            let mut updates = Vec::new();
            if !ending.asked {
                updates.extend(state.mapper.error(ErrorKind::Process, ending.last_words(), now));
            }
            updates.extend(state.mapper.abandon(now));
            updates
        });
    }

    /// Ends the session after a panic on one of its reading threads, as `finish` does.
    fn end_after_panic(&self) {
        self.core.end_after_panic(|| self.finish());
    }
}

/// Starts a turn with the user's `message`, which also names a thread without a title.
fn begin(state: &mut State, message: &UserMessage) -> Vec<Update> {
    let mut updates = Vec::new();
    if state.thread.title().is_empty() {
        let title = ide_thread::title_from(&message.text);
        if !title.is_empty() {
            updates.push(Update::Title(title));
        }
    }
    updates.extend(state.mapper.begin_turn(message, SystemTime::now()));
    state.starting = true;
    updates
}

/// What follows the answer to a request that starts a turn, or with `running` adds to one: an answer that names the
/// user message chains it to the entry `user` for rewinding; a refusal is shown and ends a turn that never began.
fn turn_after(running: bool, user: Option<String>) -> After {
    Box::new(move |result, shared| {
        let (updates, settled) = {
            let mut state = shared.core.state();
            if !running {
                state.starting = false;
            }
            let settled = (user.as_ref()).is_some_and(|user| state.prompts.settle(user, sign(result)));
            let updates = match result {
                Ok(answer) => {
                    let id = answer.pointer("/data/id").and_then(Value::as_str);
                    user.zip(id)
                        .map(|(key, id)| crate::mapping::chain(key, id))
                        .into_iter()
                        .collect()
                }
                Err(error) => {
                    state.command = None;
                    let words = match sign(result) {
                        Acceptance::Unclear if user.is_some() => unclear(error),
                        _ => error.to_string(),
                    };
                    let mut updates = state.mapper.error(ErrorKind::Api, words, SystemTime::now());
                    if !running && !state.mapper.is_running() {
                        state.interrupt = false;
                        updates.extend(state.mapper.abandon(SystemTime::now()));
                    }
                    updates
                }
            };
            (updates, settled)
        };
        shared.core.apply(updates);
        if settled {
            shared.core.emit(Event::Changed(Vec::new()));
        }
        let interrupt = {
            let mut state = shared.core.state();
            state.mapper.is_running() && std::mem::take(&mut state.interrupt)
        };
        if interrupt {
            shared.interrupt();
        }
    })
}

/// What the answer `result` to a message says of it: the server answers once it has durably admitted the message, or
/// with an error of the request where it did not; a failure of the server itself or no readable answer leaves open
/// whether it has it.
fn sign(result: &Result<Value, SessionError>) -> Acceptance {
    match result {
        Ok(_) => Acceptance::Taken,
        Err(SessionError::Server(error)) if error.status < 500 => Acceptance::Refused,
        Err(_) => Acceptance::Unclear,
    }
}

impl Session {
    /// Starts `opencode serve` as `launch` describes, filling `thread`; the version check, the handshake and opening
    /// the session follow on a thread of their own.
    ///
    /// ```no_run
    /// use std::sync::mpsc::channel;
    ///
    /// use ide_opencode::{AgentSession, Event, Launch, Session};
    /// use ide_process::Supervisor;
    /// use ide_thread::{Thread, ThreadId};
    ///
    /// let env: Vec<(String, String)> = std::env::vars().collect();
    /// let launch = Launch::new("/opt/homebrew/bin/opencode", env, "/work");
    /// let thread = Thread::new(ThreadId::from("t1"), ide_opencode::AGENT, "/work");
    /// let (tx, rx) = channel();
    /// let session = Session::start(Supervisor::global(), launch, thread, move |event| drop(tx.send(event)))?;
    /// while !session.is_ready() {
    ///     if let Event::Failed(error) = rx.recv()? {
    ///         return Err(error.into());
    ///     }
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn start(
        supervisor: &Supervisor,
        launch: Launch,
        thread: Thread,
        sink: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Session, SessionError> {
        let password = Secret::generate().map_err(|e| SessionError::Start(e.to_string()))?;
        let started = ide_agent_core::spawn(
            supervisor,
            &launch.program,
            launch.command(&password),
            launch.name.clone(),
        )?;
        let now = SystemTime::now();
        let origin = u64::try_from(now.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()).unwrap_or_default();
        let state = State {
            mapper: Mapper::new(origin),
            thread: Arc::new(thread),
            caps: Capabilities::default(),
            session_id: None,
            asks: HashMap::new(),
            children: HashMap::new(),
            starting: false,
            interrupt: false,
            command: None,
            prompts: Prompts::default(),
        };
        let shared = Arc::new(Shared {
            core: Core::new("opencode", supervisor, started.id, started.stderr, state, sink),
            launch,
            password,
            endpoint: Mutex::new(None),
            stdin: Mutex::new(Some(started.stdin)),
            stream: Mutex::new(None),
        });
        let weak = Arc::downgrade(&shared);
        supervisor.on_stop(started.id, move || {
            if let Some(shared) = weak.upgrade() {
                shared.core.set_stopping();
                shared.close();
            }
        });
        let stdout = started.stdout;
        let (url_tx, url_rx) = channel();
        let reader = shared.clone();
        let spawned = std::thread::Builder::new()
            .name("opencode-stdout".into())
            .spawn(move || {
                let read = || reader.clone().read_stdout(stdout, url_tx);
                ide_core::panic::contain("opencode: reading the server's output", read, || {
                    reader.end_after_panic()
                });
            })
            .and_then(|_| {
                let opener = shared.clone();
                std::thread::Builder::new()
                    .name("opencode-open".into())
                    .spawn(move || open::open(&opener, &url_rx))
            });
        if let Err(e) = spawned {
            supervisor.stop(started.id, ide_agent_core::END_GRACE);
            return Err(SessionError::Start(e.to_string()));
        }
        Ok(Session { shared })
    }

    ide_agent_core::core_facade!(shared.core, caps: Capabilities);

    /// OpenCode's id of the session, once it is open; resuming names it.
    pub fn session_id(&self) -> Option<String> {
        self.shared.core.state().session_id.clone()
    }

    /// The supervisor's number for the process.
    pub fn process(&self) -> ProcessId {
        self.shared.core.process()
    }

    /// Sends `message`: it starts a turn, or while one runs, is added to it (`delivery: steer`).
    pub fn send(&self, message: UserMessage) -> Result<(), SessionError> {
        if self.is_ended() {
            return Err(SessionError::Closed);
        }
        let path = self.shared.session_path("/prompt")?;
        let (running, starting, images) = {
            let state = self.shared.core.state();
            (state.mapper.is_running(), state.starting, state.caps.images())
        };
        if starting && !running {
            return Err(SessionError::Busy);
        }
        // Attached files are read here, so the state stays unlocked for the event stream meanwhile.
        let body = crate::prompt::body(&message, images, &self.shared.launch.cwd, running);
        let updates = {
            let mut state = self.shared.core.state();
            let mut updates = Vec::new();
            if running {
                updates.extend(state.mapper.steered(&message, SystemTime::now()));
            } else {
                state.command = None;
                updates.extend(begin(&mut state, &message));
            }
            updates
        };
        let user = crate::mapping::user_key(&updates);
        if let Some(user) = &user {
            self.shared.core.state().prompts.hand(user);
        }
        self.shared.core.apply(updates);
        let after = turn_after(running, user);
        drop(self.shared.call("POST", path, Some(body), Some(after), unit));
        Ok(())
    }
}

impl AgentSession for Session {
    ide_agent_core::core_calls!(shared.core, settings);

    fn is_ready(&self) -> bool {
        !self.is_ended() && self.shared.core.state().session_id.is_some()
    }

    fn submit(&self, message: UserMessage) -> Result<Option<String>, AgentError> {
        self.send(message).map(|()| None).map_err(|e| AgentError::said(&e))
    }

    fn handed(&self) -> Option<String> {
        self.shared.core.state().prompts.newest().map(str::to_owned)
    }

    fn acceptance(&self, key: &str) -> Acceptance {
        self.shared.core.state().prompts.get(key)
    }

    /// Asks OpenCode to stop the turn; open requests are refused and withdrawn.
    fn cancel(&self) {
        if self.is_ended() {
            return;
        }
        self.shared.withdraw_asks();
        let running = {
            let mut state = self.shared.core.state();
            let running = state.mapper.is_running();
            if !running && state.starting {
                state.interrupt = true;
            }
            running
        };
        if running {
            self.shared.interrupt();
        }
    }

    /// Ends the session: the server's input closes, which ends it, then the supervisor stops the process after
    /// `grace`.
    fn stop(&self, grace: Duration) {
        self.shared.core.set_stopping();
        self.shared.close();
        self.shared.core.stop(grace);
    }

    fn answer_option(&self, request: &str, choice: Choice) -> Result<(), AgentError> {
        self.answer(request, choice).map_err(|e| AgentError::said(&e))
    }

    fn answer_questions(&self, request: &str, answers: Vec<ide_thread::Answer>) -> Result<(), AgentError> {
        Session::answer_questions(self, request, answers).map_err(|e| AgentError::said(&e))
    }

    fn settings(&self) -> Option<ide_thread::Capabilities> {
        Some(self.capabilities().settings())
    }

    fn resync(&self, done: Done) -> bool {
        Session::resync(self).then(move |result| done(result.map_err(|e| AgentError::said(&e))));
        true
    }
}

/// The words for a message that has no answer saying whether OpenCode has it, as `error` tells.
fn unclear(error: &SessionError) -> String {
    let unclear = splat_i18n::t(
        "Ob der Agent die Nachricht annahm, ist unklar. Sieh im Verlauf nach, bevor du sie noch einmal sendest.",
    );
    format!("{unclear} ({error})")
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use ide_agent_core::testing;
    use ide_thread::ThreadId;

    use super::*;

    #[test]
    fn a_panic_on_a_reading_thread_ends_the_session_and_stops_the_server() {
        let dir = ide_core::testing::scratch("opencode-reader-panic");
        let script = testing::sleeper(&dir, "opencode");
        let mut launch = Launch::new(script, testing::env(&[]), dir.to_path_buf());
        launch.version = Some(crate::TESTED);
        let supervisor = Supervisor::new();
        let (tx, rx) = channel();
        let thread = Thread::new(ThreadId::from("t"), crate::AGENT, dir.to_path_buf());
        let session = Session::start(&supervisor, launch, thread, move |event| drop(tx.send(event))).unwrap();
        let shared = session.shared.clone();
        ide_core::panic::contain("opencode test", || panic!("in the mapper"), || shared.end_after_panic());
        assert!(testing::hears_end(&rx), "the tab hears the end");
        assert!(session.is_ended());
        assert!(supervisor.wait(session.process(), Duration::from_secs(10)).is_some());
    }

    #[test]
    fn a_message_is_taken_by_the_servers_answer_alone() {
        let answered = |result: Result<Value, SessionError>| {
            let (session, supervisor, _dir) = stub::idle("opencode-signs");
            session.shared.core.state().prompts.hand("user-1");
            assert_eq!(session.handed().as_deref(), Some("user-1"));
            assert_eq!(session.acceptance("user-1"), Acceptance::Open, "sending it is no sign");
            turn_after(true, Some("user-1".into()))(&result, &session.shared);
            let found = session.acceptance("user-1");
            let told = format!("{:?}", session.snapshot().entries(&ide_thread::Lane::Main));
            supervisor.stop(session.process(), Duration::ZERO);
            (found, told.contains("ist unklar"))
        };
        let status = |status| {
            SessionError::Server(ServerError {
                status,
                tag: None,
                message: "no".into(),
            })
        };
        assert_eq!(answered(Ok(json!({"data": {}}))), (Acceptance::Taken, false));
        assert_eq!(answered(Err(status(409))), (Acceptance::Refused, false));
        assert_eq!(answered(Err(status(500))), (Acceptance::Unclear, true));
        assert_eq!(answered(Err(SessionError::Timeout)), (Acceptance::Unclear, true));
    }
}
