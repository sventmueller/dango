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
mod turns;

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufReader, Write};
use std::process::ChildStdin;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ide_agent_core::json::read;
use ide_agent_core::{
    Acceptance, AgentError, AgentSession, Core, Joined, Joining, OptionAnswers, PromptSigns, Prompts, QuestionAnswers,
    SchemaPrompts, SessionSettings, TaskStops, Writer,
};
use ide_core::LockIgnoringPoison;
use ide_process::{ProcessId, Supervisor};
use ide_thread::{ErrorKind, RequestState, Status, Thread, Update, UserMessage};
use serde_json::{Value, json};

use crate::RemoteControl;
use crate::capabilities::Capabilities;
use crate::launch::Launch;
use crate::mapping::Mapper;
use crate::protocol::{Completed, method, text};
use crate::requests::Offer;
use crate::wire::{Id, Message, RpcError};
use transport::{After, Pending, REQUEST_TIMEOUT, WRITE_QUEUE};

pub use error::{CodexError, SessionError};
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
    /// The messages Codex refused to take into a turn, with their keys in the thread; they go out once it can.
    refused: VecDeque<turns::Outgoing>,
    /// The keys of the messages sent into a turn that Codex has not taken yet, the refused ones among them.
    untaken: HashSet<String>,
    prompts: Prompts,
    /// The key of the prompt whose turn was asked for and has not begun.
    opening: Option<String>,
}

ide_agent_core::session_state!(State);

impl State {
    fn new(thread: Thread, origin: u64) -> State {
        State {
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
            refused: VecDeque::new(),
            untaken: HashSet::new(),
            prompts: Prompts::default(),
            opening: None,
        }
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
            } => self.answered(id, Err(SessionError::Own(CodexError::Server(error)))),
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
                let done: Completed = read(params);
                self.core.emit(Event::Login {
                    login_id: done.login_id,
                    success: done.success,
                    error: done.error,
                });
                return;
            }
            "mcpServer/oauthLogin/completed" => {
                let done: Completed = read(params);
                self.core.emit(Event::McpLogin {
                    server: done.name.unwrap_or_default(),
                    success: done.success,
                    error: done.error,
                });
                return;
            }
            "serverRequest/resolved" => {
                if let Some(id) = read::<Completed>(params).request_id {
                    self.resolved(&id);
                }
                return;
            }
            "thread/goal/updated" | "thread/goal/cleared" => return self.goal_changed(params),
            "turn/started" if text(params, "threadId") == self.core.state().thread_id.as_deref() => {
                let opened = {
                    let mut state = self.core.state();
                    state.starting = false;
                    state.opening.take()
                };
                if let Some(key) = opened {
                    self.settled(&key, Acceptance::Taken);
                }
            }
            "turn/completed" if text(params, "threadId") == self.core.state().thread_id.as_deref() => {
                self.main_turn_ended();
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
        if matches!(method, "turn/started" | "turn/completed")
            && text(params, "threadId") == self.core.state().thread_id.as_deref()
        {
            self.send_refused();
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
        let n = self.next_ask.fetch_add(1, Ordering::SeqCst) + 1;
        let ask = self.core.state().mapper.request_id(n);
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

    /// Takes the main thread's requests out of the bookkeeping; a child's request belongs to that child.
    fn take_main_asks(&self) -> Vec<Ask> {
        let mut state = self.core.state();
        let (ours, children): (HashMap<_, _>, HashMap<_, _>) = std::mem::take(&mut state.asks)
            .into_iter()
            .partition(|(_, ask)| ask.thread.is_none() || ask.thread == state.thread_id);
        state.asks = children;
        ours.into_values().collect()
    }

    /// Dismisses the main turn's requests; a child's pending approval belongs to that child, not to Stop Turn.
    fn withdraw_asks(&self) {
        let mut updates = Vec::new();
        for ask in self.take_main_asks() {
            let _ = self.respond(ask.id.clone(), crate::requests::response(&ask.offer.kind, None));
            updates.push(withdrawn(ask));
        }
        self.core.apply(updates);
    }

    /// The main turn ended: what it still asked waits for nothing, nor do requests of threads that never showed,
    /// while a child that runs on keeps its requests.
    fn main_turn_ended(&self) {
        let updates = self.take_main_asks().into_iter().map(withdrawn).collect();
        self.core.apply(updates);
        self.expire_early_requests(true);
    }

    /// Asks the server to stop the turn; a refusal is told as a failure unless the session ends meanwhile.
    fn interrupt(self: &Arc<Self>) {
        let (thread, turn) = {
            let state = self.core.state();
            (state.thread_id.clone(), state.mapper.turn().map(str::to_string))
        };
        if let (Some(thread), Some(turn)) = (thread, turn) {
            let params = json!({"threadId": thread, "turnId": turn});
            let after: After = Box::new(|result, shared| {
                if let Err(error) = result
                    && !shared.core.is_ended()
                    && !shared.core.is_stopping()
                {
                    shared.core.fail(error.clone());
                }
            });
            drop(self.call(method::TURN_INTERRUPT, params, Some(after), reply::unit));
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
        let dropped: Vec<Update> = {
            let mut state = self.core.state();
            state.starting = false;
            state.interrupt = false;
            state.early_requests.clear();
            let State { refused, prompts, .. } = &mut *state;
            for key in refused.drain(..).filter_map(|outgoing| outgoing.shown) {
                prompts.settle(&key, Acceptance::Absent);
            }
            state.asks.drain().map(|(_, ask)| withdrawn(ask)).collect()
        };
        self.core.apply(dropped);
        self.core.tell_end(|state, ending| {
            let now = SystemTime::now();
            let mut updates = Vec::new();
            if state.thread.status() != Status::Idle && !ending.asked {
                updates.extend(state.mapper.error(ErrorKind::Process, ending.last_words(), now));
            }
            updates.extend(state.mapper.abandon(now));
            updates.extend(state.mapper.end_tasks(now));
            updates
        });
    }
}

/// The update that withdraws `ask`'s entry.
fn withdrawn(ask: Ask) -> Update {
    Update::Resolve {
        key: ask.offer.key,
        state: RequestState::Withdrawn,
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
        let state = State::new(thread, origin);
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
            return Err(SessionError::NotStarted(ide_agent_core::Cause::new(e)));
        }
        Ok(Session { shared })
    }

    ide_agent_core::core_facade!(shared.core, caps: Capabilities);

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
}

impl AgentSession for Session {
    ide_agent_core::core_calls!(shared.core);

    fn is_ready(&self) -> bool {
        !self.is_ended() && self.shared.core.state().thread_id.is_some()
    }

    fn submit(&self, message: UserMessage) -> Result<Option<String>, AgentError> {
        self.send(message).map(|()| None).map_err(|e| AgentError::said(&e))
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

    fn joining(&self) -> Option<&dyn Joining> {
        Some(self)
    }

    fn prompt_signs(&self) -> Option<&dyn PromptSigns> {
        Some(self)
    }

    fn schema_prompts(&self) -> Option<&dyn SchemaPrompts> {
        Some(self)
    }

    fn option_answers(&self) -> Option<&dyn OptionAnswers> {
        Some(self)
    }

    fn question_answers(&self) -> Option<&dyn QuestionAnswers> {
        Some(self)
    }

    fn task_stops(&self) -> Option<&dyn TaskStops> {
        Some(self)
    }

    fn session_settings(&self) -> Option<&dyn SessionSettings> {
        Some(self)
    }
}

impl Joining for Session {
    fn join(&self, message: UserMessage) -> Result<Joined, AgentError> {
        self.send_turn(message, None)
            .map(|held| held.map_or(Joined::Taken(None), Joined::Held))
            .map_err(|e| AgentError::said(&e))
    }

    fn holds(&self, key: &str) -> bool {
        self.shared.core.state().untaken.contains(key)
    }
}

impl PromptSigns for Session {
    fn handed(&self) -> Option<String> {
        self.shared.core.state().prompts.newest().map(str::to_owned)
    }

    fn acceptance(&self, key: &str) -> Acceptance {
        self.shared.core.state().prompts.get(key)
    }
}

impl SchemaPrompts for Session {
    fn submit_with_schema(&self, message: UserMessage, schema: Value) -> Result<(), AgentError> {
        self.send_with_schema(message, schema).map_err(|e| AgentError::said(&e))
    }
}

impl OptionAnswers for Session {
    fn answer_option(&self, request: &str, choice: Choice) -> Result<(), AgentError> {
        self.answer(request, choice).map_err(|e| AgentError::said(&e))
    }
}

impl QuestionAnswers for Session {
    /// Answers the questions of `request`, or the form of an MCP server with the answers as its fields.
    fn answer_questions(&self, request: &str, answers: Vec<ide_thread::Answer>) -> Result<(), AgentError> {
        Session::answer_questions(self, request, answers).map_err(|e| AgentError::said(&e))
    }
}

impl TaskStops for Session {
    fn stop_task(&self, task: &str) -> bool {
        Session::stop_task(self, task)
    }
}

impl SessionSettings for Session {
    ide_agent_core::setting_calls!();

    fn settings(&self) -> ide_thread::Capabilities {
        self.capabilities().settings()
    }
}

#[cfg(test)]
mod tests;
