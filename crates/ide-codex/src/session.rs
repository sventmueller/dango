//! A running `codex app-server`: the process the supervisor started, the lines on its pipes, the requests either
//! side waits on, and the thread the notifications fill.
//!
//! Reading and writing the pipes run on threads of their own; the methods only queue a line or take a short lock,
//! so the UI never waits for Codex.

mod answer;
mod aside;
mod error;
mod manage;
mod open;
mod overrides;
mod remote;
mod reply;
mod tasks;
mod transport;

use std::collections::{HashMap, HashSet};
use std::io::{BufReader, Write};
use std::process::ChildStdin;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ide_agent_core::{AgentSession, Core, SendFailure, SessionState, Writer};
use ide_core::LockIgnoringPoison;
use ide_process::{ProcessId, Supervisor};
use ide_thread::{ErrorKind, RequestState, Status, Thread, Update, UserMessage};
use serde_json::{Value, json};

use crate::RemoteControl;
use crate::capabilities::Capabilities;
use crate::launch::Launch;
use crate::mapping::Mapper;
use crate::protocol::{method, text};
use crate::requests::Offer;
use crate::wire::{Id, Message, RpcError};
use transport::{After, Pending, REQUEST_TIMEOUT, WRITE_QUEUE};

pub use error::SessionError;
pub use ide_agent_core::Choice;
pub(crate) use open::initialize_params;
use overrides::Overrides;
pub use reply::Reply;
pub(crate) use reply::typed;

/// The longest message read from the server.
const MAX_MESSAGE: usize = 256 * 1024 * 1024;

/// What a session tells the UI, on one of the session's threads: never `StreamGap`, `StreamResumed` or `McpChanged`.
pub type Event = ide_agent_core::Event<SessionError>;

type Answer = Result<Value, SessionError>;

struct Ask {
    id: Id,
    offer: Offer,
    thread: Option<String>,
}

struct State {
    mapper: Mapper,
    thread: Arc<Thread>,
    caps: Capabilities,
    /// Codex's id for the thread, once it opened it.
    thread_id: Option<String>,
    asks: HashMap<String, Ask>,
    overrides: Overrides,
    /// `turn/start` went out and the turn has no id yet.
    starting: bool,
    /// The user stopped a turn that had no id yet.
    interrupt: bool,
    remote: RemoteControl,
    shared_children: HashSet<String>,
    /// The threads of the shared server that other clients started, whose events are theirs.
    shared_foreign: HashSet<String>,
    early_requests: Vec<tasks::EarlyRequest>,
    /// The side questions, asked and waiting.
    asides: aside::Asides,
    /// The thread's goal as Codex last reported it.
    goal: Option<crate::manage::Goal>,
}

impl SessionState for State {
    fn thread(&self) -> &Arc<Thread> {
        &self.thread
    }
    fn thread_mut(&mut self) -> &mut Arc<Thread> {
        &mut self.thread
    }
}

struct Shared {
    core: Core<State, SessionError>,
    launch: Launch,
    /// What goes to the server's input, already framed.
    writer: Writer,
    pending: Mutex<HashMap<i64, Pending>>,
    next_id: AtomicI64,
    next_ask: AtomicU64,
}

/// A running Codex session; clones share it. It runs until `stop`, the supervisor ends it or the server exits.
#[derive(Clone)]
pub struct Session {
    shared: Arc<Shared>,
}

impl Shared {
    fn pending(&self) -> MutexGuard<'_, HashMap<i64, Pending>> {
        self.pending.lock_ignoring_poison()
    }

    /// Reads the server's output until it ends.
    fn read(self: Arc<Self>, stdout: std::process::ChildStdout, upgraded: Sender<()>) {
        let mut reader = BufReader::with_capacity(64 * 1024, stdout);
        if self.launch.shared {
            self.read_websocket(&mut reader, upgraded);
            self.finish();
            return;
        }
        ide_agent_core::lines::read_lines(&mut reader, MAX_MESSAGE, "codex", |text| {
            if let Some(message) = Message::parse(text) {
                self.dispatch(message);
            }
        });
        self.finish();
    }

    fn dispatch(self: &Arc<Self>, message: Message) {
        match message {
            Message::Response {
                id: Id::Number(id),
                result,
            } => self.answered(id, Ok(result)),
            Message::Error {
                id: Some(Id::Number(id)),
                error,
            } => self.answered(id, Err(SessionError::Server(error))),
            Message::Notification { method, params } => self.on_notification(&method, &params),
            Message::Request { id, method, params } => self.on_request(id, &method, &params),
            Message::Response { .. } | Message::Error { .. } => {}
        }
    }

    fn on_notification(self: &Arc<Self>, method: &str, params: &Value) {
        if self.aside_notification(method, params) {
            return;
        }
        if self.launch.shared && !self.shared_notification(method, params) {
            return;
        }
        match method {
            "account/login/completed" => {
                self.core.emit(Event::Login {
                    login_id: text(params, "loginId").map(str::to_string),
                    success: params.get("success").and_then(Value::as_bool).unwrap_or(false),
                    error: text(params, "error").map(str::to_string),
                });
                return;
            }
            "mcpServer/oauthLogin/completed" => {
                self.core.emit(Event::McpLogin {
                    server: text(params, "name").unwrap_or_default().to_string(),
                    success: params.get("success").and_then(Value::as_bool).unwrap_or(false),
                    error: text(params, "error").map(str::to_string),
                });
                return;
            }
            "serverRequest/resolved" => {
                if let Some(id) = params
                    .get("requestId")
                    .and_then(|i| serde_json::from_value::<Id>(i.clone()).ok())
                {
                    self.resolved(&id);
                }
                return;
            }
            "thread/goal/updated" | "thread/goal/cleared" => return self.goal_changed(params),
            "turn/started" if text(params, "threadId") == self.core.state().thread_id.as_deref() => {
                self.core.state().starting = false;
            }
            _ => {}
        }
        let (mut updates, learned) = {
            let mut state = self.core.state();
            let State { mapper, caps, .. } = &mut *state;
            mapper.notification(method, params, caps, SystemTime::now())
        };
        if method == "turn/completed" && !self.core.state().asks.is_empty() {
            updates.push(Update::Status(Status::RequiresAction));
        }
        self.core.apply(updates);
        if learned {
            self.core.emit(Event::Capabilities);
        }
        self.replay_task_requests();
        if method == "turn/started"
            && text(params, "threadId") == self.core.state().thread_id.as_deref()
            && std::mem::take(&mut self.core.state().interrupt)
        {
            self.interrupt();
        }
    }

    fn on_request(self: &Arc<Self>, id: Id, method: &str, params: &Value) {
        if self.decline_aside_request(&id, method, params) {
            return;
        }
        if self.defer_task_request(&id, method, params) {
            return;
        }
        if self.launch.shared && !text(params, "threadId").is_some_and(|thread| self.owns_thread(thread)) {
            return;
        }
        let ask = format!("p{}", self.next_ask.fetch_add(1, Ordering::SeqCst) + 1);
        let taken = self
            .core
            .state()
            .mapper
            .task_request(&ask, method, params, SystemTime::now());
        let Some((offer, updates)) = taken else {
            let error = RpcError::new(RpcError::METHOD_NOT_FOUND, format!("{method} is not supported"));
            let _ = self.write(&Message::Error { id: Some(id), error });
            return;
        };
        self.core.state().asks.insert(
            ask,
            Ask {
                id,
                offer,
                thread: text(params, "threadId").map(str::to_string),
            },
        );
        self.core.apply(updates);
    }

    /// The server no longer needs the answer to its request `id`, such as when the turn was stopped.
    fn resolved(&self, id: &Id) {
        let updates = {
            let mut state = self.core.state();
            state.early_requests.retain(|request| &request.id != id);
            let Some(ask) = state.asks.iter().find(|(_, a)| a.id == *id).map(|(k, _)| k.clone()) else {
                return;
            };
            let Some(ask) = state.asks.remove(&ask) else {
                return;
            };
            let mut updates = vec![Update::Resolve {
                key: ask.offer.key,
                state: RequestState::Withdrawn,
            }];
            if state.asks.is_empty() && state.thread.status() == Status::RequiresAction {
                updates.push(Update::Status(if state.mapper.turn().is_some() || state.starting {
                    Status::Running
                } else {
                    Status::Idle
                }));
            }
            updates
        };
        self.core.apply(updates);
    }

    /// Dismisses the main turn's requests; a child's pending approval belongs to that child, not to Stop Turn.
    fn withdraw_asks(&self) {
        let asks = {
            let mut state = self.core.state();
            let (ours, children): (HashMap<_, _>, HashMap<_, _>) = std::mem::take(&mut state.asks)
                .into_iter()
                .partition(|(_, ask)| ask.thread.is_none() || ask.thread == state.thread_id);
            state.asks = children;
            ours.into_values().collect::<Vec<_>>()
        };
        let mut updates = Vec::new();
        for ask in asks {
            let _ = self.respond(ask.id, crate::requests::response(&ask.offer.kind, None));
            updates.push(Update::Resolve {
                key: ask.offer.key,
                state: RequestState::Withdrawn,
            });
        }
        self.core.apply(updates);
    }

    fn interrupt(self: &Arc<Self>) {
        let (thread, turn) = {
            let state = self.core.state();
            (state.thread_id.clone(), state.mapper.turn().map(str::to_string))
        };
        if let (Some(thread), Some(turn)) = (thread, turn) {
            let params = json!({"threadId": thread, "turnId": turn});
            drop(self.call(method::TURN_INTERRUPT, params, None, reply::unit));
        }
    }

    /// The server's output ended: the process is gone or was stopped.
    fn finish(&self) {
        if !self.core.begin_end() {
            return;
        }
        self.writer.close();
        self.pending().clear();
        self.core.state().asides.clear();
        let withdrawn: Vec<Update> = {
            let mut state = self.core.state();
            state.starting = false;
            state.interrupt = false;
            (state.asks.drain())
                .map(|(_, ask)| Update::Resolve {
                    key: ask.offer.key,
                    state: RequestState::Withdrawn,
                })
                .collect()
        };
        self.core.apply(withdrawn);
        self.core.tell_end(|state, ending| {
            let now = SystemTime::now();
            let mut updates = Vec::new();
            if state.thread.status() != Status::Idle {
                if !ending.asked {
                    updates.extend(state.mapper.error(ErrorKind::Process, ending.last_words(), now));
                }
                updates.extend(state.mapper.abandon(now));
            }
            updates.extend(state.mapper.end_tasks(now));
            updates
        });
    }
}

/// Writes what `queue` holds to the server's input, after the upgrade to a WebSocket where `upgrade` waits for it.
fn write_lines(mut stdin: ChildStdin, queue: &Receiver<Vec<u8>>, upgrade: Option<Receiver<()>>) {
    if let Some(upgraded) = upgrade {
        let asked = stdin
            .write_all(&crate::ws::upgrade_request())
            .and_then(|()| stdin.flush());
        if asked.is_err() || upgraded.recv().is_err() {
            return;
        }
    }
    ide_agent_core::writer::write_all(stdin, queue, "codex");
}

impl Session {
    /// Starts `codex app-server` as `launch` describes, filling `thread`; the version check, the handshake and
    /// opening the thread follow on a thread of their own.
    ///
    /// ```no_run
    /// use std::sync::mpsc::channel;
    ///
    /// use ide_codex::{AgentSession, Event, Launch, Session};
    /// use ide_process::Supervisor;
    /// use ide_thread::{Thread, ThreadId};
    ///
    /// let env: Vec<(String, String)> = std::env::vars().collect();
    /// let launch = Launch::new("/opt/homebrew/bin/codex", env, "/work");
    /// let thread = Thread::new(ThreadId::from("t1"), ide_codex::AGENT, "/work");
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
        mut launch: Launch,
        thread: Thread,
        sink: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Session, SessionError> {
        launch.shared = launch.joins_shared();
        let started = ide_agent_core::spawn(supervisor, &launch.program, launch.command(), launch.name.clone())?;
        let now = SystemTime::now();
        let origin = u64::try_from(now.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()).unwrap_or_default();
        let (writer, queue) = Writer::new(WRITE_QUEUE);
        let (upgraded, upgrade) = channel();
        let upgrade = launch.shared.then_some(upgrade);
        let state = State {
            mapper: Mapper::new(origin),
            thread: Arc::new(thread),
            caps: Capabilities::default(),
            thread_id: None,
            asks: HashMap::new(),
            overrides: Overrides::default(),
            starting: false,
            interrupt: false,
            remote: RemoteControl::Off,
            shared_children: HashSet::new(),
            shared_foreign: HashSet::new(),
            early_requests: Vec::new(),
            asides: aside::Asides::default(),
            goal: None,
        };
        let shared = Arc::new(Shared {
            core: Core::new("codex", supervisor, started.id, started.stderr, state, sink),
            launch,
            writer,
            pending: Mutex::new(HashMap::new()),
            next_id: AtomicI64::new(1),
            next_ask: AtomicU64::new(0),
        });
        let weak = Arc::downgrade(&shared);
        supervisor.on_stop(started.id, move || {
            if let Some(shared) = weak.upgrade() {
                shared.core.set_stopping();
                shared.writer.close();
            }
        });
        let (stdin, stdout) = (started.stdin, started.stdout);
        let spawned = std::thread::Builder::new()
            .name("codex-writer".into())
            .spawn(move || write_lines(stdin, &queue, upgrade))
            .and_then(|_| {
                let reader = shared.clone();
                std::thread::Builder::new().name("codex-reader".into()).spawn(move || {
                    let read = || reader.clone().read(stdout, upgraded);
                    let end = || reader.core.end_after_panic(|| reader.finish());
                    ide_core::panic::contain("codex: reading from the server", read, end);
                })
            })
            .and_then(|_| {
                let opener = shared.clone();
                std::thread::Builder::new()
                    .name("codex-open".into())
                    .spawn(move || open::open(&opener))
            });
        if let Err(e) = spawned {
            supervisor.stop(started.id, ide_agent_core::END_GRACE);
            return Err(SessionError::Start(e.to_string()));
        }
        Ok(Session { shared })
    }

    /// The thread as it is now.
    pub fn snapshot(&self) -> Thread {
        Thread::clone(&self.shared.core.state().thread)
    }

    /// Reads the thread without copying it.
    pub fn with_thread<R>(&self, read: impl FnOnce(&Thread) -> R) -> R {
        self.shared.core.with_thread(read)
    }

    /// What the server, the account and the thread offer.
    pub fn capabilities(&self) -> Capabilities {
        self.shared.core.state().caps.clone()
    }

    /// Codex's id for the thread, once it opened it; resuming names it.
    pub fn session_id(&self) -> Option<String> {
        self.shared.core.state().thread_id.clone()
    }

    /// How the session was started, with the program and environment Codex's other commands take too.
    pub fn launch(&self) -> &Launch {
        &self.shared.launch
    }

    /// The supervisor's number for the process.
    pub fn process(&self) -> ProcessId {
        self.shared.core.process()
    }

    /// The latest unified diff of what the running or last turn changed.
    pub fn turn_diff(&self) -> Option<String> {
        self.shared.core.state().mapper.diff().map(str::to_string)
    }

    fn thread_id(&self) -> Result<String, SessionError> {
        if self.is_ended() {
            return Err(SessionError::Closed);
        }
        self.shared.core.state().thread_id.clone().ok_or(SessionError::Closed)
    }

    /// Sends `message`: it starts a turn, or while one runs, is added to it (`turn/steer`).
    pub fn send(&self, message: UserMessage) -> Result<(), SessionError> {
        self.send_turn(message, None)
    }

    /// Starts a turn whose final answer follows the JSON schema `schema` (`outputSchema` of `turn/start`, C63);
    /// while a turn runs it is `Busy`, as steering takes no schema.
    pub fn send_with_schema(&self, message: UserMessage, schema: Value) -> Result<(), SessionError> {
        self.send_turn(message, Some(schema))
    }

    fn send_turn(&self, message: UserMessage, schema: Option<Value>) -> Result<(), SessionError> {
        let thread = self.thread_id()?;
        let (running, starting) = {
            let state = self.shared.core.state();
            (state.mapper.turn().map(str::to_string), state.starting)
        };
        if let Some(turn) = running {
            if schema.is_some() {
                return Err(SessionError::Busy);
            }
            return self.steer(&thread, &turn, &message);
        }
        if starting {
            return Err(SessionError::Busy);
        }
        let input = self.input(&message);
        let (params, overrides, updates) = {
            let mut state = self.shared.core.state();
            if state.starting || state.mapper.turn().is_some() {
                return Err(SessionError::Busy);
            }
            let mut updates = Vec::new();
            if state.thread.title().is_empty() {
                let title = ide_thread::title_from(&message.text);
                if !title.is_empty() {
                    updates.push(Update::Title(title));
                }
            }
            let (key, begun) = state.mapper.begin_turn(&message, SystemTime::now());
            updates.extend(begun);
            let overrides = std::mem::take(&mut state.overrides);
            let mut params = json!({"threadId": thread});
            params["input"] = Value::Array(input);
            params["clientUserMessageId"] = json!(key);
            overrides.write(&mut params, state.caps.model.as_deref(), state.caps.effort.as_deref());
            #[cfg(feature = "orders")]
            if let Some(bounds) = &self.shared.launch.confinement {
                bounds.bound_turn(&mut params);
            }
            if let Some(schema) = schema {
                params["outputSchema"] = schema;
            }
            state.starting = true;
            (params, overrides, updates)
        };
        self.shared.core.apply(updates);
        let after: After = Box::new(move |result, shared| {
            let updates = {
                let mut state = shared.core.state();
                state.starting = false;
                match result {
                    Ok(result) => {
                        if let Some(turn) = result.get("turn").and_then(|t| text(t, "id")) {
                            state.mapper.turn_answered(turn);
                        }
                        Vec::new()
                    }
                    Err(error) => {
                        // A stop asked for while this turn was starting has nothing left to stop.
                        state.interrupt = false;
                        state.overrides.restore(overrides);
                        let (kind, message) = match error {
                            SessionError::Server(error) => (
                                error.data.as_ref().map_or(ErrorKind::Api, crate::mapping::error_kind),
                                error.message.clone(),
                            ),
                            error => (ErrorKind::Process, error.to_string()),
                        };
                        let mut updates = state.mapper.error(kind, message, SystemTime::now());
                        updates.extend(state.mapper.abandon(SystemTime::now()));
                        updates
                    }
                }
            };
            shared.core.apply(updates);
        });
        self.shared
            .call(method::TURN_START, params, Some(after), reply::unit)
            .submitted()
    }

    /// The `input` items of `message`, built without the state's lock, as they read files and encode images.
    fn input(&self, message: &UserMessage) -> Vec<Value> {
        let images = self.shared.core.state().caps.images();
        crate::prompt::input(message, images, &self.shared.launch.cwd)
    }

    fn steer(&self, thread: &str, turn: &str, message: &UserMessage) -> Result<(), SessionError> {
        let input = self.input(message);
        let (params, updates) = {
            let mut state = self.shared.core.state();
            let (key, updates) = state.mapper.steered(message, SystemTime::now());
            let mut params = json!({"threadId": thread});
            params["input"] = Value::Array(input);
            params["expectedTurnId"] = json!(turn);
            params["clientUserMessageId"] = json!(key);
            (params, updates)
        };
        self.shared.core.apply(updates);
        let after: After = Box::new(|result, shared| {
            if let Err(error) = result {
                let updates = shared
                    .core
                    .state()
                    .mapper
                    .error(ErrorKind::Turn, error.to_string(), SystemTime::now());
                shared.core.apply(updates);
            }
        });
        self.shared
            .call(method::TURN_STEER, params, Some(after), reply::unit)
            .submitted()
    }
}

/// `error` as the driver takes a prompt's refusal.
fn send_failure(error: SessionError) -> SendFailure {
    match error {
        SessionError::Busy => SendFailure::Busy,
        other => SendFailure::Failed(other.to_string()),
    }
}

impl AgentSession for Session {
    fn thread(&self) -> Arc<Thread> {
        self.shared.core.snapshot()
    }

    fn is_ready(&self) -> bool {
        !self.is_ended() && self.shared.core.state().thread_id.is_some()
    }

    fn is_ended(&self) -> bool {
        self.shared.core.is_ended()
    }

    fn submit(&self, message: UserMessage) -> Result<Option<String>, SendFailure> {
        self.send(message).map(|()| None).map_err(send_failure)
    }

    fn takes_schema(&self) -> bool {
        true
    }

    fn submit_with_schema(&self, message: UserMessage, schema: Value) -> Result<(), SendFailure> {
        self.send_with_schema(message, schema).map_err(send_failure)
    }

    /// Asks Codex to stop the turn; open requests are answered as dismissed and withdrawn.
    fn cancel(&self) {
        if self.is_ended() {
            return;
        }
        self.shared.withdraw_asks();
        let known = {
            let mut state = self.shared.core.state();
            let known = state.mapper.turn().is_some();
            if !known && state.starting {
                state.interrupt = true;
            }
            known
        };
        if known {
            self.shared.interrupt();
        }
    }

    /// Ends the session: the server's input closes, then the supervisor stops the process after `grace`.
    fn stop(&self, grace: Duration) {
        self.shared.core.set_stopping();
        self.shared.writer.close();
        self.shared.core.stop(grace);
    }

    fn answer_option(&self, request: &str, choice: Choice) -> Result<(), String> {
        self.answer(request, choice).map_err(|e| e.to_string())
    }

    /// Answers the questions of `request`, or the form of an MCP server with the answers as its fields.
    fn answer_questions(&self, request: &str, answers: Vec<ide_thread::Answer>) -> Result<(), String> {
        let form: serde_json::Map<String, Value> = (answers.iter())
            .map(|a| (a.question.clone(), Value::from(a.answer.clone())))
            .collect();
        Session::answer_questions(self, request, answers)
            .or_else(|_| self.answer_form(request, Value::Object(form)))
            .map_err(|e| e.to_string())
    }

    fn stop_task(&self, task: &str) -> bool {
        Session::stop_task(self, task)
    }

    fn settings(&self) -> Option<ide_thread::Capabilities> {
        Some(self.capabilities().settings())
    }

    fn set_mode(&self, mode: &str) -> Result<(), String> {
        Session::set_mode(self, mode).map_err(|e| ide_core::explain::Explain::explain(&e))
    }

    fn set_option(&self, option: &str, value: &str) -> Result<(), String> {
        Session::set_option(self, option, value).map_err(|e| ide_core::explain::Explain::explain(&e))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use ide_thread::ThreadId;

    use super::*;

    #[test]
    fn a_panic_on_the_reading_thread_ends_the_session_and_stops_the_server() {
        let dir = ide_core::testing::scratch("codex-reader-panic");
        let script = dir.join("codex");
        std::fs::write(&script, "#!/bin/sh\nexec sleep 30\n").unwrap();
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let mut launch = Launch::new(script, vec![("PATH".into(), "/usr/bin:/bin".into())], dir.to_path_buf());
        launch.version = Some(crate::TESTED);
        let supervisor = Supervisor::new();
        let (tx, rx) = channel();
        let thread = Thread::new(ThreadId::from("t"), crate::AGENT, dir.to_path_buf());
        let session = Session::start(&supervisor, launch, thread, move |event| drop(tx.send(event))).unwrap();
        let shared = session.shared.clone();
        let end = || shared.core.end_after_panic(|| shared.finish());
        ide_core::panic::contain("codex test", || panic!("in the mapper"), end);
        let ended = std::iter::from_fn(|| rx.recv_timeout(Duration::from_secs(10)).ok())
            .any(|event| matches!(event, Event::Ended { .. }));
        assert!(ended, "the tab hears the end");
        assert!(session.is_ended());
        assert!(supervisor.wait(session.process(), Duration::from_secs(10)).is_some());
    }
}
