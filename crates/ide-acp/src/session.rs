//! A running ACP agent: the process the supervisor started, the protocol connection over its pipes, and the thread
//! the connection fills.
//!
//! The connection runs on a thread of its own, and every request waits for its answer as a task of that
//! connection, so neither the UI nor the connection's dispatch ever waits for the agent. Opening a session and the
//! settings have deadlines; a turn runs until the agent ends it or the user cancels it.

use std::collections::HashMap;
use std::future::Future;
use std::io::{self, BufReader, Read};
use std::path::PathBuf;
use std::process::{ChildStdin, ChildStdout};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant, SystemTime};

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::schema as acp;
use agent_client_protocol::{Agent, Builder, ByteStreams, Client, ConnectionTo, JsonRpcRequest, Responder};
use futures::channel::oneshot;
use ide_agent_core::{AgentError, AgentSession, Core, SessionState};
use ide_core::LockIgnoringPoison;
use ide_process::framing::{self, Line};
use ide_process::{ProcessId, Supervisor};
use ide_thread::{Decision, ErrorKind, RequestState, Status, Thread, Update, UserMessage};

use crate::capabilities::{Capabilities, Learn};
use crate::launch::Launch;
use crate::mapping::Mapper;
use crate::prompt;

mod aside;
mod ending;
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub mod fuzzing;
mod handover;
mod sign_out;

/// How long the agent's output may stay open after its process is gone; what it wrote last is still read meanwhile.
const EXIT_GRACE: Duration = Duration::from_secs(1);

/// How long the agent may take to answer `initialize`.
const INITIALIZE: Duration = Duration::from_secs(60);

/// How long the agent may take to open a session; loading one replays the whole conversation, so it gets longer.
const NEW_SESSION: Duration = Duration::from_secs(60);
const LOAD_SESSION: Duration = Duration::from_secs(180);

/// How long the agent may take to switch a mode or an option.
const SETTING: Duration = Duration::from_secs(30);

/// The longest line of the agent's output that is read; a longer one is skipped, so that it costs neither the memory
/// nor the session.
const LINE_LIMIT: usize = 64 * 1024 * 1024;

/// The agent's output as the connection reads it: whole lines, without those longer than `limit`.
struct Lines<R> {
    reader: BufReader<R>,
    limit: usize,
    line: Vec<u8>,
    at: usize,
}

impl<R: Read> Lines<R> {
    fn new(inner: R, limit: usize) -> Lines<R> {
        Lines {
            reader: BufReader::with_capacity(64 * 1024, inner),
            limit,
            line: Vec::new(),
            at: 0,
        }
    }
}

impl<R: Read> Read for Lines<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        while self.at == self.line.len() {
            if self.line.capacity() > 1024 * 1024 {
                self.line = Vec::new();
            }
            self.at = 0;
            match framing::read_line(&mut self.reader, &mut self.line, self.limit)? {
                Line::Read => {}
                Line::TooLong => ide_core::diag::report(
                    "acp: a line of the agent was skipped",
                    format_args!("it is longer than {} MiB", self.limit >> 20),
                ),
                Line::End => return Ok(0),
            }
        }
        let n = buf.len().min(self.line.len() - self.at);
        buf[..n].copy_from_slice(&self.line[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

/// What a session tells the UI, on one of the session's threads: `Changed`, `Capabilities`, `Failed` and `Ended`.
pub type Event = ide_agent_core::Event<SessionError>;

/// Why a session cannot do what was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionError {
    /// The program is not there.
    NotFound(PathBuf),
    /// The process did not start.
    Start(String),
    /// The agent, by name, cannot skip the project's configuration and the workspace is not trusted (E22).
    Untrusted(String),
    /// The agent wants a sign-in before it opens a session; the methods are in the capabilities.
    SignIn,
    /// The agent speaks a protocol version this build does not.
    Version(u16),
    /// The agent answered a request with an error.
    Agent(String),
    /// The agent did not answer this request in time.
    Timeout(&'static str),
    /// No permission request with this id waits for an answer.
    UnknownRequest(String),
    /// The session has no live connection.
    Closed,
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SessionError::NotFound(path) => write!(f, "{} is not there", path.display()),
            SessionError::Start(why) => write!(f, "the agent did not start: {why}"),
            SessionError::Untrusted(name) => write!(f, "{name} would load the project's configuration"),
            SessionError::SignIn => write!(f, "the agent asks for a sign-in"),
            SessionError::Version(v) => write!(f, "the agent speaks protocol version {v}"),
            SessionError::Agent(why) => write!(f, "{why}"),
            SessionError::Timeout(method) => write!(f, "the agent did not answer {method} in time"),
            SessionError::UnknownRequest(id) => write!(f, "no request {id} waits for an answer"),
            SessionError::Closed => write!(f, "the session has ended"),
        }
    }
}

impl ide_core::explain::Explain for SessionError {
    fn explain(&self) -> String {
        use splat_i18n::{t, tf};
        match self {
            SessionError::NotFound(path) => tf("{} wurde nicht gefunden.", &[&path.display().to_string()]),
            SessionError::Start(why) => tf("Der Agent ist nicht gestartet: {}", &[why]),
            SessionError::Untrusted(name) => tf("{} startet nur in einem vertrauten Arbeitsbereich.", &[name]),
            SessionError::SignIn => t("Der Agent verlangt eine Anmeldung.").to_string(),
            SessionError::Version(version) => tf(
                "Der Agent spricht die Protokollversion {}, diese App Version 1",
                &[&version.to_string()],
            ),
            SessionError::Agent(why) => why.clone(),
            SessionError::Timeout(method) => tf("Der Agent hat auf {} nicht rechtzeitig geantwortet.", &[method]),
            SessionError::UnknownRequest(_) => t("Diese Anfrage wartet nicht mehr auf eine Antwort.").to_string(),
            SessionError::Closed => t("Die Sitzung ist beendet.").to_string(),
        }
    }
}

impl std::error::Error for SessionError {}

impl ide_agent_core::Failure for SessionError {
    fn kind(&self) -> ide_agent_core::FailureKind {
        use ide_agent_core::FailureKind;
        match self {
            SessionError::NotFound(_) => FailureKind::NotFound,
            SessionError::Start(why) => FailureKind::Start(why.clone()),
            SessionError::SignIn => FailureKind::SignIn(None),
            SessionError::Version(version) => FailureKind::Version(*version),
            _ => FailureKind::Other,
        }
    }

    fn error_kind(&self) -> ide_agent_core::ErrorKind {
        use ide_agent_core::ErrorKind;
        match self {
            SessionError::Closed => ErrorKind::Closed,
            SessionError::Timeout(_) => ErrorKind::Timeout,
            SessionError::Agent(_) => ErrorKind::Refused,
            _ => ErrorKind::Failed,
        }
    }
}

impl From<ide_agent_core::StartError> for SessionError {
    fn from(error: ide_agent_core::StartError) -> SessionError {
        match error {
            ide_agent_core::StartError::NotFound(path) => SessionError::NotFound(path),
            ide_agent_core::StartError::Start(why) => SessionError::Start(why),
        }
    }
}

pub use ide_agent_core::Choice;

struct Ask {
    responder: Responder<acp::RequestPermissionResponse>,
    options: Vec<acp::PermissionOption>,
    /// Whether it is about a git command that destroys work, for which no rule may be stored (E27).
    destructive: bool,
}

/// The option `choice` stands for; for a destructive git command, allowing always counts as allowing once, so that
/// the agent stores no rule for it.
fn picked(options: &[acp::PermissionOption], choice: Choice, destructive: bool) -> Option<&acp::PermissionOption> {
    let Choice::Option(n) = choice else {
        return None;
    };
    match options.get(n) {
        Some(option) if destructive && option.kind == acp::PermissionOptionKind::AllowAlways => {
            options.iter().find(|o| o.kind == acp::PermissionOptionKind::AllowOnce)
        }
        other => other,
    }
}

struct State {
    mapper: Mapper,
    thread: Arc<Thread>,
    caps: Capabilities,
    session: Option<acp::SessionId>,
    asks: HashMap<String, Ask>,
    /// The fork answering a question beside the conversation, while it does.
    side: Option<aside::Side>,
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
    connection: Mutex<Option<ConnectionTo<Agent>>>,
    shutdown: Mutex<Option<oneshot::Sender<()>>>,
    next_ask: AtomicU64,
}

/// A running ACP session; clones share it. It runs until `stop`, the supervisor ends it or the agent exits.
#[derive(Clone)]
pub struct Session {
    shared: Arc<Shared>,
}

impl Shared {
    fn connection(&self) -> Option<ConnectionTo<Agent>> {
        self.connection.lock_ignoring_poison().clone()
    }

    fn on_update(&self, notification: acp::SessionNotification) {
        let (updates, learned) = {
            let mut state = self.core.state();
            if let Some(side) = state.side.as_mut().filter(|side| side.is(&notification.session_id)) {
                side.take(&notification.update);
                return;
            }
            let State { mapper, caps, .. } = &mut *state;
            mapper.update(&notification.update, caps, SystemTime::now())
        };
        self.core.apply(updates);
        if learned {
            self.core.emit(Event::Capabilities);
        }
    }

    fn on_permission(
        &self,
        request: acp::RequestPermissionRequest,
        responder: Responder<acp::RequestPermissionResponse>,
    ) {
        let aside = self
            .core
            .state()
            .side
            .as_ref()
            .is_some_and(|side| side.is(&request.session_id));
        if request.options.is_empty() || aside {
            // Nothing to choose from means nothing the user could allow, and a question beside the conversation runs
            // no tools; either request is refused (E146).
            let _ = responder.respond(acp::RequestPermissionResponse::new(
                acp::RequestPermissionOutcome::Cancelled,
            ));
            return;
        }
        let id = format!("p{}", self.next_ask.fetch_add(1, Ordering::SeqCst) + 1);
        let updates = {
            let mut state = self.core.state();
            let updates = state
                .mapper
                .permission(&id, &request.tool_call, &request.options, SystemTime::now());
            let destructive = state.mapper.is_destructive(&request.tool_call);
            state.asks.insert(
                id,
                Ask {
                    responder,
                    options: request.options,
                    destructive,
                },
            );
            updates
        };
        self.core.apply(updates);
    }

    /// Answers every open permission request as cancelled, as the protocol asks when a turn is cancelled.
    fn withdraw_asks(&self) {
        let asks: Vec<(String, Ask)> = self.core.state().asks.drain().collect();
        let mut updates = Vec::new();
        for (id, ask) in asks {
            let _ = ask.responder.respond(acp::RequestPermissionResponse::new(
                acp::RequestPermissionOutcome::Cancelled,
            ));
            updates.push(Update::Resolve {
                key: format!("permission-{id}"),
                state: RequestState::Withdrawn,
            });
        }
        self.core.apply(updates);
    }
}

/// Whether `error` only says that the connection is gone, which `finish` reports with the agent's last words.
fn closed(error: &agent_client_protocol::Error) -> bool {
    agent_client_protocol::is_incoming_transport_closed(error) || agent_client_protocol::is_connection_terminated(error)
}

/// `future`'s output, or `None` when `limit` passes first.
async fn within<T>(limit: Duration, future: impl Future<Output = T>) -> Option<T> {
    let (fire, fired) = oneshot::channel::<()>();
    ide_core::timer::after(limit, move || {
        let _ = fire.send(());
    });
    match futures::future::select(std::pin::pin!(future), fired).await {
        futures::future::Either::Left((output, _)) => Some(output),
        futures::future::Either::Right(_) => None,
    }
}

/// The error a request that passed its deadline ends with.
fn timed_out(method: &str) -> agent_client_protocol::Error {
    agent_client_protocol::Error::new(
        acp::ErrorCode::InternalError,
        format!("the agent did not answer {method} in time"),
    )
}

/// Sends `request` and waits for the answer, up to `limit` when given, as a task of the connection; hands it to
/// `then` there. When the connection takes no more tasks, `then` hears that at once.
fn ask<Req>(
    connection: &ConnectionTo<Agent>,
    request: Req,
    limit: Option<Duration>,
    then: impl FnOnce(Result<Req::Response, agent_client_protocol::Error>) + Send + 'static,
) where
    Req: JsonRpcRequest + Send + 'static,
    Req::Response: Send + 'static,
{
    let method = request.method().to_string();
    let sent = connection.send_request(request);
    let slot = Arc::new(Mutex::new(Some(then)));
    let theirs = slot.clone();
    let task = async move {
        let answer = match limit {
            Some(limit) => within(limit, sent.block_task())
                .await
                .unwrap_or_else(|| Err(timed_out(&method))),
            None => sent.block_task().await,
        };
        let then = theirs.lock_ignoring_poison().take();
        if let Some(then) = then {
            ide_core::lane::contained(|| then(answer));
        }
        Ok(())
    };
    if let Err(error) = connection.spawn(task) {
        let then = slot.lock_ignoring_poison().take();
        if let Some(then) = then {
            ide_core::lane::contained(|| then(Err(error)));
        }
    }
}

impl Session {
    /// Starts the agent as `launch` describes, filling `thread`; the connection opens a session once the agent
    /// answered `initialize`.
    ///
    /// ```no_run
    /// use std::sync::mpsc::channel;
    ///
    /// use ide_acp::{AgentSession, Event, Launch, Session};
    /// use ide_process::Supervisor;
    /// use ide_thread::{Thread, ThreadId};
    ///
    /// let env: Vec<(String, String)> = std::env::vars().collect();
    /// let launch = Launch::new("gemini", "Gemini CLI", "/opt/homebrew/bin/gemini", vec!["--acp".into()], env, "/work");
    /// let thread = Thread::new(ThreadId::from("t1"), "gemini", "/work");
    /// let (tx, rx) = channel();
    /// let session = Session::start(Supervisor::global(), launch, thread, move |event| drop(tx.send(event)))?;
    /// while !matches!(rx.recv()?, Event::Capabilities) {}
    /// assert_eq!(session.snapshot().agent(), "gemini");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn start(
        supervisor: &Supervisor,
        launch: Launch,
        thread: Thread,
        sink: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Session, SessionError> {
        if !launch.program.is_file() {
            return Err(SessionError::NotFound(launch.program.clone()));
        }
        if !launch.may_start() {
            return Err(SessionError::Untrusted(launch.name.clone()));
        }
        let started = ide_agent_core::spawn(supervisor, &launch.program, launch.command(), launch.name.clone())?;
        let (shutdown, closed) = oneshot::channel();
        let state = State {
            mapper: Mapper::new(),
            thread: Arc::new(thread),
            caps: Capabilities::default(),
            session: None,
            asks: HashMap::new(),
            side: None,
        };
        let shared = Arc::new(Shared {
            core: Core::new("acp", supervisor, started.id, started.stderr, state, sink),
            launch,
            connection: Mutex::new(None),
            shutdown: Mutex::new(Some(shutdown)),
            next_ask: AtomicU64::new(0),
        });
        let weak = Arc::downgrade(&shared);
        supervisor.on_stop(started.id, move || {
            if let Some(shared) = weak.upgrade() {
                shared.core.set_stopping();
                if let Some(shutdown) = shared.shutdown.lock_ignoring_poison().take() {
                    let _ = shutdown.send(());
                }
            }
        });
        let (stdin, stdout) = (started.stdin, started.stdout);
        let (watcher, watched) = (supervisor.clone(), Arc::downgrade(&shared));
        let runner = shared.clone();
        let spawned = ide_core::thread::detach("acp-exit", move || watch(&watcher, started.id, &watched))
            .map_err(|unstarted| unstarted.error)
            .and_then(|()| {
                ide_core::thread::detach(&format!("acp-{}", runner.launch.agent), move || {
                    ide_core::priority::set_qos(ide_core::priority::Qos::UserInitiated);
                    let run = || connect(runner.clone(), stdin, stdout, closed);
                    let end = || runner.core.end_after_panic(|| runner.finish(Ok(())));
                    ide_core::panic::contain("acp: running the connection", run, end);
                })
                .map_err(|unstarted| unstarted.error)
            });
        if let Err(error) = spawned {
            shared.core.stop(ide_agent_core::END_GRACE);
            return Err(SessionError::Start(error.to_string()));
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

    /// What the agent and its session offer.
    pub fn capabilities(&self) -> Capabilities {
        self.shared.core.state().caps.clone()
    }

    /// The agent's id for the session, once it opened one.
    pub fn session_id(&self) -> Option<String> {
        self.shared.core.state().session.as_ref().map(|s| s.0.to_string())
    }

    fn ready(&self) -> Result<(ConnectionTo<Agent>, acp::SessionId), SessionError> {
        let connection = self.shared.connection().ok_or(SessionError::Closed)?;
        let session = self.shared.core.state().session.clone().ok_or(SessionError::Closed)?;
        Ok((connection, session))
    }

    /// Sends `message` as a prompt; the turn runs until the agent answers it.
    pub fn send(&self, message: UserMessage) -> Result<(), SessionError> {
        let (connection, session) = self.ready()?;
        let (blocks, updates) = {
            let mut state = self.shared.core.state();
            let blocks = prompt::blocks(&message, &state.caps, &self.shared.launch);
            (blocks, state.mapper.begin_turn(&message, SystemTime::now()))
        };
        self.shared.core.apply(updates);
        let shared = self.shared.clone();
        ask(
            &connection,
            acp::PromptRequest::new(session, blocks),
            None,
            move |result| {
                if result.as_ref().is_err_and(closed) {
                    return;
                }
                let updates = {
                    let mut state = shared.core.state();
                    match &result {
                        Ok(response) => {
                            let mut updates = state.mapper.end_turn(response.stop_reason, SystemTime::now());
                            updates.extend(crate::usage::response(response));
                            updates
                        }
                        Err(error) => {
                            let mut updates =
                                state
                                    .mapper
                                    .error(ErrorKind::Api, error.message.clone(), SystemTime::now());
                            updates.push(Update::Status(Status::Idle));
                            updates
                        }
                    }
                };
                shared.withdraw_asks();
                shared.core.apply(updates);
            },
        );
        Ok(())
    }

    /// Answers the permission request `request` with `choice`.
    pub fn answer(&self, request: &str, choice: Choice) -> Result<(), SessionError> {
        let ask = self
            .shared
            .core
            .state()
            .asks
            .remove(request)
            .ok_or_else(|| SessionError::UnknownRequest(request.to_string()))?;
        let picked = picked(&ask.options, choice, ask.destructive);
        let (outcome, decision) = match picked {
            Some(option) => {
                let decision = match option.kind {
                    acp::PermissionOptionKind::AllowOnce => Decision::Allowed {
                        always: false,
                        edited: false,
                    },
                    acp::PermissionOptionKind::AllowAlways => Decision::Allowed {
                        always: true,
                        edited: false,
                    },
                    _ => Decision::Denied { message: None },
                };
                let selected = acp::SelectedPermissionOutcome::new(option.option_id.clone());
                (acp::RequestPermissionOutcome::Selected(selected), decision)
            }
            None => (
                acp::RequestPermissionOutcome::Cancelled,
                Decision::Denied { message: None },
            ),
        };
        ask.responder
            .respond(acp::RequestPermissionResponse::new(outcome))
            .map_err(|e| SessionError::Agent(e.message))?;
        let still_asking = !self.shared.core.state().asks.is_empty();
        let mut updates = vec![Update::Resolve {
            key: format!("permission-{request}"),
            state: RequestState::Decided(decision),
        }];
        if !still_asking {
            updates.push(Update::Status(Status::Running));
        }
        self.shared.core.apply(updates);
        Ok(())
    }

    /// Switches the session to mode `id`.
    pub fn set_mode(&self, id: &str) -> Result<(), SessionError> {
        let (connection, session) = self.ready()?;
        let shared = self.shared.clone();
        let mode = id.to_string();
        ask(
            &connection,
            acp::SetSessionModeRequest::new(session, id.to_string()),
            Some(SETTING),
            move |result| match result {
                Ok(_) => {
                    shared.core.state().caps.mode = Some(mode.clone());
                    shared.core.apply(vec![Update::Mode(mode)]);
                    shared.core.emit(Event::Capabilities);
                }
                Err(error) => shared.core.fail(SessionError::Agent(error.message)),
            },
        );
        Ok(())
    }

    /// Sets the select option `option` to `value`, such as the model.
    pub fn set_option(&self, option: &str, value: &str) -> Result<(), SessionError> {
        self.configure(
            option,
            acp::SessionConfigOptionValue::ValueId {
                value: value.to_string().into(),
            },
        )
    }

    /// Turns the on/off option `option` on or off.
    pub fn set_flag(&self, option: &str, on: bool) -> Result<(), SessionError> {
        self.configure(option, acp::SessionConfigOptionValue::Boolean { value: on })
    }

    fn configure(&self, option: &str, value: acp::SessionConfigOptionValue) -> Result<(), SessionError> {
        let (connection, session) = self.ready()?;
        let shared = self.shared.clone();
        let request = acp::SetSessionConfigOptionRequest::new(session, option.to_string(), value);
        ask(&connection, request, Some(SETTING), move |result| match result {
            Ok(response) => {
                let updates = {
                    let mut state = shared.core.state();
                    state.caps.learn_options(&response.config_options);
                    state.mapper.options_changed(&state.caps)
                };
                shared.core.apply(updates);
                shared.core.emit(Event::Capabilities);
            }
            Err(error) => shared.core.fail(SessionError::Agent(error.message)),
        });
        Ok(())
    }

    /// Signs in with `method`, one of the capabilities' methods the agent runs itself, and then opens the session.
    pub fn authenticate(&self, method: &str) -> Result<(), SessionError> {
        let connection = self.shared.connection().ok_or(SessionError::Closed)?;
        let shared = self.shared.clone();
        let later = connection.clone();
        // Signing in may wait for the user in a browser, so it has no deadline; opening the session after it has.
        ask(
            &connection,
            acp::AuthenticateRequest::new(method.to_string()),
            None,
            move |result| match result {
                Ok(_) => {
                    let opening = shared.clone();
                    let task = async move {
                        if let Err(error) = open(&opening, &later).await {
                            opening.core.fail(error);
                        }
                        Ok(())
                    };
                    if let Err(error) = shared.connection().map_or(Err(SessionError::Closed), |c| {
                        c.spawn(task).map_err(|e| SessionError::Agent(e.message))
                    }) {
                        shared.core.fail(error);
                    }
                }
                Err(error) => shared.core.fail(SessionError::Agent(error.message)),
            },
        );
        Ok(())
    }
}

impl AgentSession for Session {
    ide_agent_core::core_calls!(shared.core, settings);

    fn is_ready(&self) -> bool {
        !self.is_ended() && self.shared.core.state().session.is_some()
    }

    fn submit(&self, message: UserMessage) -> Result<Option<String>, AgentError> {
        self.send(message).map(|()| None).map_err(|e| AgentError::explained(&e))
    }

    /// Asks the agent to stop the turn; open permission requests are withdrawn.
    fn cancel(&self) {
        let Ok((connection, session)) = self.ready() else {
            return;
        };
        self.shared.withdraw_asks();
        if let Err(error) = connection.send_notification(acp::CancelNotification::new(session))
            && !self.shared.core.is_stopping()
        {
            self.shared.core.fail(SessionError::Agent(error.message));
        }
    }

    /// Ends the session: the connection closes, then the supervisor stops the process after `grace`.
    fn stop(&self, grace: Duration) {
        self.shared.core.set_stopping();
        if let Some(shutdown) = self.shared.shutdown.lock_ignoring_poison().take() {
            let _ = shutdown.send(());
        }
        self.shared.core.stop(grace);
    }

    fn answer_option(&self, request: &str, choice: Choice) -> Result<(), AgentError> {
        self.answer(request, choice).map_err(|e| AgentError::explained(&e))
    }

    fn settings(&self) -> Option<Capabilities> {
        Some(self.capabilities())
    }
}

/// Ends the session once its process is gone, should the agent's output stay open after it, such as through a child
/// the agent started.
fn watch(supervisor: &Supervisor, process: ProcessId, shared: &Weak<Shared>) {
    while supervisor.wait(process, Duration::from_secs(60)).is_none() {
        if shared.strong_count() == 0 {
            return;
        }
    }
    let deadline = Instant::now() + EXIT_GRACE;
    while Instant::now() < deadline {
        match shared.upgrade() {
            Some(shared) if !shared.core.is_ended() => {}
            _ => return,
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    if let Some(shared) = shared.upgrade()
        && let Some(shutdown) = shared.shutdown.lock_ignoring_poison().take()
    {
        let _ = shutdown.send(());
    }
}

/// Runs the connection over the agent's pipes until it closes or `closed` fires.
fn connect(shared: Arc<Shared>, stdin: ChildStdin, stdout: ChildStdout, closed: oneshot::Receiver<()>) {
    let transport = ByteStreams::new(
        blocking::Unblock::new(stdin),
        blocking::Unblock::new(Lines::new(stdout, LINE_LIMIT)),
    );
    let updates = shared.clone();
    let asks = shared.clone();
    let main = shared.clone();
    let result = futures::executor::block_on(
        // Unguarded, as the v1 guard turns an agent of another protocol version into an error that names the
        // version only in its text; `initialize` checks the version itself.
        Builder::new(Client)
            .name(ide_core::identity::identity().name.as_str())
            .on_receive_notification(
                async move |notification: acp::SessionNotification, _cx| {
                    updates.on_update(notification);
                    Ok(())
                },
                agent_client_protocol::on_receive_notification!(),
            )
            .on_receive_request(
                async move |request: acp::RequestPermissionRequest, responder, _cx| {
                    asks.on_permission(request, responder);
                    Ok(())
                },
                agent_client_protocol::on_receive_request!(),
            )
            .connect_with(transport, async move |connection: ConnectionTo<Agent>| {
                *main.connection.lock_ignoring_poison() = Some(connection.clone());
                let serve = async {
                    match initialize(&main, &connection).await {
                        Ok(()) => match open(&main, &connection).await {
                            Ok(()) | Err(SessionError::SignIn) => {}
                            Err(error) => main.core.fail(error),
                        },
                        Err(error) => main.core.fail(error),
                    }
                    // A clean end of the agent's output does not end this future by itself (agent-client-protocol 5.4).
                    connection.incoming_closed().await;
                };
                futures::future::select(std::pin::pin!(serve), closed).await;
                Ok(())
            }),
    );
    shared.finish(result);
}

async fn initialize(shared: &Shared, connection: &ConnectionTo<Agent>) -> Result<(), SessionError> {
    let request = acp::InitializeRequest::new(ProtocolVersion::V1).client_info(acp::Implementation::new(
        &ide_core::identity::identity().name,
        &ide_core::identity::identity().version,
    ));
    let response = within(INITIALIZE, connection.send_request(request).block_task())
        .await
        .ok_or(SessionError::Timeout("initialize"))?
        .map_err(|e| SessionError::Agent(e.message))?;
    let version = response.protocol_version.as_u16();
    shared.core.state().caps.learn_initialize(&response);
    shared.core.emit(Event::Capabilities);
    if version != ProtocolVersion::V1.as_u16() {
        return Err(SessionError::Version(version));
    }
    Ok(())
}

/// Opens the session: loads the one to continue where the agent can, else starts a new one.
async fn open(shared: &Shared, connection: &ConnectionTo<Agent>) -> Result<(), SessionError> {
    let launch = &shared.launch;
    let meta = launch.session_meta.as_ref().and_then(|m| m.as_object().cloned());
    let (can_load, servers) = {
        let state = shared.core.state();
        let servers = handover::handover(launch.handed_servers(), &state.caps, &launch.env, &launch.cwd);
        (state.caps.load_session, servers)
    };
    let opened = match launch.resume.clone().filter(|_| can_load) {
        Some(id) => {
            let request = acp::LoadSessionRequest::new(id.clone(), launch.folder())
                .mcp_servers(servers)
                .meta(meta);
            let session = acp::SessionId::new(id);
            shared.core.state().session = Some(session.clone());
            // The agent replays the whole conversation while it loads, so what the thread showed goes first.
            shared.core.apply(vec![Update::Clear]);
            within(LOAD_SESSION, connection.send_request(request).block_task())
                .await
                .map(|answer| answer.map(|r| (session, r.modes, r.config_options)))
                .ok_or("session/load")
        }
        None => {
            let request = acp::NewSessionRequest::new(launch.folder())
                .mcp_servers(servers)
                .meta(meta);
            within(NEW_SESSION, connection.send_request(request).block_task())
                .await
                .map(|answer| answer.map(|r| (r.session_id, r.modes, r.config_options)))
                .ok_or("session/new")
        }
    };
    let opened = match opened {
        Ok(answer) => answer,
        Err(method) => {
            shared.core.state().session = None;
            return Err(SessionError::Timeout(method));
        }
    };
    let (session, modes, options) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            shared.core.state().session = None;
            if error.code == acp::ErrorCode::AuthRequired {
                shared.core.fail(SessionError::SignIn);
                return Err(SessionError::SignIn);
            }
            return Err(SessionError::Agent(error.message));
        }
    };
    let updates = {
        let mut state = shared.core.state();
        let State { mapper, caps, .. } = &mut *state;
        caps.learn_modes(modes.as_ref());
        caps.learn_options(options.as_deref().unwrap_or_default());
        let mut updates = mapper.settle(SystemTime::now());
        updates.push(Update::Session(session.0.to_string()));
        if let Some(mode) = &caps.mode {
            updates.push(Update::Mode(mode.clone()));
        }
        updates.extend(mapper.options_changed(caps));
        updates.push(Update::Status(Status::Idle));
        state.session = Some(session);
        updates
    };
    shared.core.apply(updates);
    shared.core.emit(Event::Capabilities);
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn options() -> Vec<acp::PermissionOption> {
        serde_json::from_value(json!([
            {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
            {"optionId": "always", "name": "Always allow git", "kind": "allow_always"},
            {"optionId": "reject", "name": "Reject", "kind": "reject_once"}
        ]))
        .unwrap()
    }

    #[test]
    fn a_request_without_an_answer_ends_at_its_deadline() {
        let silent = futures::future::pending::<()>();
        let start = Instant::now();
        assert_eq!(
            futures::executor::block_on(within(Duration::from_millis(20), silent)),
            None
        );
        assert!(start.elapsed() >= Duration::from_millis(20));
        let answered = futures::future::ready(7);
        assert_eq!(
            futures::executor::block_on(within(Duration::from_secs(5), answered)),
            Some(7)
        );
        assert_eq!(
            SessionError::Timeout("initialize").to_string(),
            "the agent did not answer initialize in time"
        );
    }

    #[test]
    fn an_overlong_line_of_the_agent_is_skipped_and_the_lines_after_it_pass_whole() {
        let input = b"{\"a\":1}\nxxxxxxxxxxxx\n{\"b\":22}\n{\"c\":3}".to_vec();
        let mut lines = Lines::new(&input[..], 9);
        let (mut out, mut buf) = (Vec::new(), [0u8; 3]);
        loop {
            let n = lines.read(&mut buf).unwrap();
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n]);
        }
        assert_eq!(out, b"{\"a\":1}\n{\"b\":22}\n{\"c\":3}");
        assert_eq!(lines.read(&mut buf).unwrap(), 0);
        assert_eq!(lines.read(&mut []).unwrap(), 0);
    }

    #[test]
    fn allowing_a_destructive_git_command_always_stores_no_rule() {
        let options = options();
        let id = |o: Option<&acp::PermissionOption>| o.map(|o| o.option_id.0.to_string());
        assert_eq!(id(picked(&options, Choice::Option(1), true)), Some("allow".into()));
        assert_eq!(id(picked(&options, Choice::Option(1), false)), Some("always".into()));
        assert_eq!(id(picked(&options, Choice::Option(2), true)), Some("reject".into()));
        assert_eq!(id(picked(&options, Choice::Dismiss, true)), None);
        let only_always: Vec<acp::PermissionOption> = options.into_iter().skip(1).collect();
        assert_eq!(id(picked(&only_always, Choice::Option(0), true)), None);
    }
}
