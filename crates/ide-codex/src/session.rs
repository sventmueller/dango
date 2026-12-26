//! A running `codex app-server`: the process the supervisor started, the lines on its pipes, the requests either
//! side waits on, and the thread the notifications fill.
//!
//! Reading and writing the pipes run on threads of their own; the methods only queue a line or take a short lock,
//! so the UI never waits for Codex.

mod answer;
mod aside;
mod extras;
mod manage;
mod open;
mod overrides;
mod remote;
mod tasks;
mod transport;
mod turns;

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufReader, Write};
use std::process::ChildStdin;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use ide_agent_core::asks::withdrawn;
use ide_agent_core::json::read;
use ide_agent_core::turn::Awaited;
use ide_agent_core::{
    Acceptance, AgentError, AgentSession, Asks, Core, Joined, Joining, OptionAnswers, PromptSigns, Prompts,
    QuestionAnswers, SchemaPrompts, SessionSettings, TaskStops, Writer,
};
use ide_core::LockIgnoringPoison;
use ide_process::{ProcessId, Supervisor};
use ide_thread::{ErrorKind, Status, Thread, Update, UserMessage};
use serde_json::{Value, json};

use crate::RemoteControl;
use crate::capabilities::Capabilities;
use crate::launch::Launch;
use crate::mapping::Mapper;
use crate::protocol::{Completed, method, text};
use crate::reply;
use crate::requests::Offer;
use crate::wire::{Id, Message, RpcError};
use transport::{After, Pending, REQUEST_TIMEOUT, WRITE_QUEUE, report};

pub use crate::error::{CodexError, SessionError};
pub use crate::reply::Reply;
pub use ide_agent_core::Choice;
pub(crate) use open::initialize_params;
use overrides::Overrides;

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

impl ide_agent_core::Ask for Ask {
    fn key(&self) -> &str {
        &self.offer.key
    }
}

struct State {
    mapper: Mapper,
    thread: Arc<Thread>,
    caps: Capabilities,
    /// Codex's id for the thread, once it opened it.
    thread_id: Option<String>,
    asks: Asks<Ask>,
    overrides: Overrides,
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
}

ide_agent_core::session_state!(State);

impl State {
    fn new(thread: Thread, origin: u64) -> State {
        State {
            mapper: Mapper::new(origin),
            thread: Arc::new(thread),
            caps: Capabilities::default(),
            thread_id: None,
            asks: Asks::default(),
            overrides: Overrides::default(),
            remote: RemoteControl::Off,
            shared_children: HashSet::new(),
            shared_foreign: HashSet::new(),
            early_requests: Vec::new(),
            asides: aside::Asides::default(),
            goal: None,
            refused: VecDeque::new(),
            untaken: HashSet::new(),
            prompts: Prompts::default(),
        }
    }

    /// Message `key` waits for Codex no more, as `found` says; whether that is news.
    fn settled(&mut self, key: &str, found: Acceptance) -> bool {
        let held = self.untaken.remove(key);
        self.prompts.settle(key, found) || held
    }

    /// Takes the main thread's requests out; a child's request belongs to that child.
    fn take_main_asks(&mut self) -> Vec<Ask> {
        let State { asks, thread_id, .. } = self;
        let ours = asks.take_where(|ask| ask.thread.is_none() || ask.thread == *thread_id);
        ours.into_iter().map(|(_, ask)| ask).collect()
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
        ide_agent_core::lines::read_lines(&mut reader, MAX_MESSAGE, "codex", |text| self.heard(text));
        self.finish();
    }

    fn heard(self: &Arc<Self>, text: &str) {
        match Message::parse(text) {
            Some(message) => self.dispatch(message),
            None if text.trim().is_empty() => {}
            None => ide_core::diag::report("codex: what is not a message", format_args!("{} bytes", text.len())),
        }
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
            Message::Error { id: None, error } => {
                ide_core::diag::report("codex: the server could not read a message", error);
            }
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
            _ => {}
        }
        let own = text(params, "threadId") == self.core.state().thread_id.as_deref();
        let (begins, ends) = (own && method == "turn/started", own && method == "turn/completed");
        if ends {
            // Nor do requests of threads that never showed wait for anything once the main turn ended.
            self.expire_early_requests(true);
        }
        let (awaited, taken, learned) = self.core.change(|state| {
            // What the main turn still asked waits for nothing, while a child that runs on keeps its requests.
            let ended = if ends { state.take_main_asks() } else { Vec::new() };
            let mut updates: Vec<Update> = ended.iter().map(|ask| withdrawn(&*ask.offer.key)).collect();
            let awaited = if begins {
                state.mapper.turn_state().awaited()
            } else {
                Awaited::default()
            };
            let taken = (awaited.key.as_deref()).is_some_and(|key| state.settled(key, Acceptance::Taken));
            let State { mapper, caps, .. } = state;
            let (mapped, learned) = mapper.notification(method, params, caps, SystemTime::now());
            updates.extend(mapped);
            if method == "turn/completed" && !state.asks.is_empty() {
                updates.push(Update::Status(Status::RequiresAction));
            }
            (updates, (awaited, taken, learned))
        });
        if taken {
            self.core.emit(Event::Changed(Vec::new()));
        }
        if learned {
            self.core.emit(Event::Capabilities);
        }
        self.replay_task_requests();
        if awaited.stop {
            self.interrupt();
        }
        if begins || ends {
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
        let unknown = self.core.change(|state| {
            let ask = state.mapper.request_id(n);
            let taken = (state.mapper).task_request(&ask, method, params, SystemTime::now());
            let Some((offer, updates)) = taken else {
                return (Vec::new(), Some(id));
            };
            let thread = text(params, "threadId").map(str::to_string);
            state.asks.insert(ask, Ask { id, offer, thread });
            (updates, None)
        });
        if unknown.is_some() {
            let error = RpcError::new(RpcError::METHOD_NOT_FOUND, format!("{method} is not supported"));
            if let Err(error) = self.write(&Message::Error { id: unknown, error }) {
                report("declining an unknown request", &error);
            }
        }
    }

    /// The server no longer needs the answer to its request `id`, such as when the turn was stopped.
    fn resolved(&self, id: &Id) {
        self.core.update(|state| {
            state.early_requests.retain(|request| &request.id != id);
            let mut updates = state.asks.withdraw(|ask| ask.id == *id);
            if !updates.is_empty() {
                let over = state.mapper.turn_state().is_idle();
                updates.extend(state.asks.resumed(state.thread.status(), over));
            }
            updates
        });
    }

    /// Dismisses the main turn's requests; a child's pending approval belongs to that child, not to Stop Turn.
    fn withdraw_asks(&self) {
        self.core.update(|state| {
            let dismissed = state.take_main_asks().into_iter().map(|ask| {
                if let Err(error) = self.respond(ask.id, crate::requests::response(&ask.offer.kind, None)) {
                    report("dismissing a request for the user", &error);
                }
                withdrawn(ask.offer.key)
            });
            let mut updates: Vec<Update> = dismissed.collect();
            let over = state.mapper.turn_state().is_idle();
            updates.extend(state.asks.resumed(state.thread.status(), over));
            updates
        });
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
                if let Err(error) = result {
                    shared.core.fail_unless_ending(error.clone());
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
        // Taken out first, as a reply dropped unanswered may call back, and no lock is held for that.
        let unanswered = std::mem::take(&mut *self.pending());
        drop(unanswered);
        let asides = std::mem::take(&mut self.core.state().asides);
        drop(asides);
        self.core.update(|state| {
            state.early_requests.clear();
            for key in state.refused.drain(..).filter_map(|outgoing| outgoing.shown) {
                state.prompts.settle(&key, Acceptance::Absent);
            }
            state.asks.withdraw(|_| true)
        });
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

/// Writes what `queue` holds to the server's input, after the upgrade to a WebSocket where `upgrade` waits for it.
fn write_lines(mut stdin: ChildStdin, queue: &Receiver<Vec<u8>>, upgrade: Option<Receiver<()>>) {
    if let Some(upgraded) = upgrade {
        let asked = stdin
            .write_all(&crate::ws::upgrade_request())
            .and_then(|()| stdin.flush());
        if let Err(error) = asked {
            return ide_core::diag::report("codex: asking the shared server for a WebSocket", error);
        }
        // Without an answer to the upgrade the reader tells why.
        if upgraded.recv().is_err() {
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
        let (writer, queue) = Writer::new(WRITE_QUEUE);
        let (upgraded, upgrade) = channel();
        let upgrade = launch.shared.then_some(upgrade);
        let state = State::new(thread, ide_agent_core::mapping::new_origin());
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
            return Err(shared.core.not_started(e));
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
    ide_agent_core::shared_extras!();

    fn is_ready(&self) -> bool {
        !self.is_ended() && self.shared.core.state().thread_id.is_some()
    }

    fn submit(&self, message: UserMessage) -> Result<Option<String>, AgentError> {
        self.send(message).map(|()| None).map_err(|e| AgentError::explained(&e))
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
            if !known {
                state.mapper.stop_once_begun();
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
            .map_err(|e| AgentError::explained(&e))
    }

    fn holds(&self, key: &str) -> bool {
        self.shared.core.state().untaken.contains(key)
    }
}

ide_agent_core::prompt_signs!(Session, shared.core);

impl SchemaPrompts for Session {
    fn submit_with_schema(&self, message: UserMessage, schema: Value) -> Result<(), AgentError> {
        self.send_with_schema(message, schema)
            .map_err(|e| AgentError::explained(&e))
    }
}

impl OptionAnswers for Session {
    fn answer_option(&self, request: &str, choice: Choice) -> Result<(), AgentError> {
        self.answer(request, choice).map_err(|e| AgentError::explained(&e))
    }
}

impl QuestionAnswers for Session {
    /// Answers the questions of `request`, or the form of an MCP server with the answers as its fields.
    fn answer_questions(&self, request: &str, answers: Vec<ide_thread::Answer>) -> Result<(), AgentError> {
        Session::answer_questions(self, request, answers).map_err(|e| AgentError::explained(&e))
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
