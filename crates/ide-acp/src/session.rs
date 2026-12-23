//! A running ACP agent: the process the supervisor started, the protocol connection over its pipes, and the thread
//! the connection fills.
//!
//! The connection runs on a thread of its own, and every request waits for its answer as a task of that
//! connection, so neither the UI nor the connection's dispatch ever waits for the agent. Opening a session and the
//! settings have deadlines; a turn runs until the agent ends it or the user cancels it.
#![deny(clippy::indexing_slicing)]

use std::future::Future;
use std::io::{self, BufReader, Read};
use std::process::{ChildStdin, ChildStdout};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant, SystemTime};

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::schema as acp;
use agent_client_protocol::{Agent, Builder, ByteStreams, Client, ConnectionTo, JsonRpcRequest};
use futures::channel::oneshot;
use ide_agent_core::{
    Acceptance, AgentError, AgentSession, Asks, Core, OptionAnswers, PromptSigns, Prompts, SessionSettings,
};
use ide_core::LockIgnoringPoison;
use ide_process::framing::{self, Line};
use ide_process::{ProcessId, Supervisor};
use ide_thread::{ErrorKind, Status, Thread, Update, UserMessage};

use crate::capabilities::{Capabilities, Learn};
use crate::launch::Launch;
use crate::mapping::Mapper;
use crate::prompt;
use crate::usage::{Prompt, PromptAnswer};

mod acceptance;
mod aside;
mod ending;
mod error;
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub mod fuzzing;
mod handover;
mod permission;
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
        let pending = self.line.get(self.at..).unwrap_or_default();
        let n = buf.len().min(pending.len());
        if let (Some(to), Some(from)) = (buf.get_mut(..n), pending.get(..n)) {
            to.copy_from_slice(from);
        }
        self.at += n;
        Ok(n)
    }
}

/// What a session tells the UI, on one of the session's threads: `Changed`, `Capabilities`, `Failed` and `Ended`.
pub type Event = ide_agent_core::Event<SessionError>;

pub use error::{AcpError, SessionError};
pub use ide_agent_core::Choice;

use permission::Ask;

struct State {
    mapper: Mapper,
    thread: Arc<Thread>,
    caps: Capabilities,
    session: Option<acp::SessionId>,
    asks: Asks<Ask>,
    /// The fork answering a question beside the conversation, while it does.
    side: Option<aside::Side>,
    prompts: Prompts,
}

ide_agent_core::session_state!(State);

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

/// The turn kept for a prompt whose attachments are being read, given back when the prompt does not go out.
struct Reserved<'a> {
    shared: &'a Shared,
}

impl Drop for Reserved<'_> {
    fn drop(&mut self) {
        self.shared.core.state().mapper.turn.release();
    }
}

impl Shared {
    fn connection(&self) -> Option<ConnectionTo<Agent>> {
        self.connection.lock_ignoring_poison().clone()
    }

    fn on_update(&self, notification: acp::SessionNotification) {
        let (learned, taken) = self.core.change(|state| {
            if let Some(side) = state.side.as_mut().filter(|side| side.is(&notification.session_id)) {
                side.take(&notification.update);
                return (Vec::new(), (false, false));
            }
            let taken = acceptance::is_of_turn(&notification.update) && state.works_on_prompt();
            let State { mapper, caps, .. } = state;
            let (updates, learned) = mapper.update(&notification.update, caps, SystemTime::now());
            (updates, (learned, taken))
        });
        if taken {
            self.core.emit(Event::Changed(Vec::new()));
        }
        if learned {
            self.core.emit(Event::Capabilities);
        }
    }
}

impl Shared {
    fn send_cancel(&self, connection: &ConnectionTo<Agent>, session: acp::SessionId) {
        if let Err(error) = connection.send_notification(acp::CancelNotification::new(session)) {
            let error = SessionError::Own(AcpError::Agent(error.message));
            self.core.fail_unless_ending(error);
        }
    }

    /// The agent answered the prompt `key`, which ends its turn.
    fn prompt_answered(&self, key: &str, result: &Result<PromptAnswer, agent_client_protocol::Error>) {
        self.core.update(|state| {
            let found = match result {
                Ok(_) => Acceptance::Taken,
                Err(_) => Acceptance::Refused,
            };
            state.prompts.settle(key, found);
            if !state.mapper.prompt_answered(key) {
                return Vec::new();
            }
            let mut updates = state.withdraw_asks();
            let now = SystemTime::now();
            match result {
                Ok(answer) => {
                    updates.extend(state.mapper.end_turn(answer.response.stop_reason, now));
                    updates.extend(crate::usage::response(answer));
                }
                Err(error) => updates.extend(state.mapper.turn_failed(ErrorKind::Api, error.message.clone(), now)),
            }
            updates
        });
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
            return Err(SessionError::Own(AcpError::Untrusted(launch.name.clone())));
        }
        let started = ide_agent_core::spawn(supervisor, &launch.program, launch.command(), launch.name.clone())?;
        let (shutdown, closed) = oneshot::channel();
        let state = State {
            mapper: Mapper::new(),
            thread: Arc::new(thread),
            caps: Capabilities::default(),
            session: None,
            asks: Asks::default(),
            side: None,
            prompts: Prompts::default(),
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
            return Err(shared.core.not_started(error));
        }
        Ok(Session { shared })
    }

    ide_agent_core::core_facade!(shared.core, caps: Capabilities);

    /// The agent's id for the session, once it opened one.
    pub fn session_id(&self) -> Option<String> {
        self.shared.core.state().session.as_ref().map(|s| s.0.to_string())
    }

    fn ready(&self) -> Result<(ConnectionTo<Agent>, acp::SessionId), SessionError> {
        let connection = self.shared.connection().ok_or(SessionError::Closed)?;
        let session = self.shared.core.state().session.clone().ok_or(SessionError::Closed)?;
        Ok((connection, session))
    }

    /// Sends `message` as a prompt; the turn runs until the agent answers it, and until then no other one starts.
    pub fn send(&self, message: UserMessage) -> Result<(), SessionError> {
        let (connection, session) = self.ready()?;
        let caps = {
            let mut state = self.shared.core.state();
            if !state.mapper.turn.reserve() {
                return Err(SessionError::Busy);
            }
            state.caps.clone()
        };
        let reserved = Reserved { shared: &self.shared };
        // Attached files are read here, so the state stays unlocked for the agent's updates meanwhile.
        let blocks = prompt::blocks(&message, &caps, &self.shared.launch);
        if self.is_ended() {
            return Err(SessionError::Closed);
        }
        let key = self.shared.core.try_change(|state| {
            let begun = state.mapper.begin_turn(&message, SystemTime::now());
            let (key, updates) = begun.ok_or(SessionError::Busy)?;
            state.prompts.hand(&key);
            Ok::<_, SessionError>((updates, key))
        })?;
        drop(reserved);
        let (shared, prompt) = (self.shared.clone(), key.clone());
        let request = Prompt(acp::PromptRequest::new(session.clone(), blocks));
        ask(&connection, request, None, move |result| {
            // What a gone connection leaves of the turn ends with the session.
            if !result.as_ref().is_err_and(closed) {
                shared.prompt_answered(&prompt, &result);
            }
        });
        if self.shared.core.state().mapper.prompt_sent(&key) {
            self.shared.send_cancel(&connection, session);
        }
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
                    shared.core.update(|state| {
                        state.caps.mode = Some(mode.clone());
                        vec![Update::Mode(mode)]
                    });
                    shared.core.emit(Event::Capabilities);
                }
                Err(error) => shared.core.fail(SessionError::Own(AcpError::Agent(error.message))),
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
                shared.core.update(|state| {
                    state.caps.learn_options(&response.config_options);
                    state.mapper.options_changed(&state.caps)
                });
                shared.core.emit(Event::Capabilities);
            }
            Err(error) => shared.core.fail(SessionError::Own(AcpError::Agent(error.message))),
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
                        c.spawn(task).map_err(|e| SessionError::Own(AcpError::Agent(e.message)))
                    }) {
                        shared.core.fail(error);
                    }
                }
                Err(error) => shared.core.fail(SessionError::Own(AcpError::Agent(error.message))),
            },
        );
        Ok(())
    }
}

impl AgentSession for Session {
    ide_agent_core::core_calls!(shared.core);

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
        let later = self.shared.core.change(|state| {
            state.mapper.turn.stop_once_begun();
            (state.withdraw_asks(), state.mapper.turn.awaited().stop)
        });
        if !later {
            self.shared.send_cancel(&connection, session);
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

    fn prompt_signs(&self) -> Option<&dyn PromptSigns> {
        Some(self)
    }

    fn option_answers(&self) -> Option<&dyn OptionAnswers> {
        Some(self)
    }

    fn session_settings(&self) -> Option<&dyn SessionSettings> {
        Some(self)
    }
}

ide_agent_core::prompt_signs!(Session, shared.core);

impl OptionAnswers for Session {
    fn answer_option(&self, request: &str, choice: Choice) -> Result<(), AgentError> {
        self.answer(request, choice).map_err(|e| AgentError::explained(&e))
    }
}

impl SessionSettings for Session {
    ide_agent_core::setting_calls!();

    fn settings(&self) -> ide_thread::Capabilities {
        self.capabilities()
    }

    fn set_flag(&self, option: &str, on: bool) -> Result<(), AgentError> {
        Session::set_flag(self, option, on).map_err(|e| AgentError::explained(&e))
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
                            Ok(()) | Err(SessionError::SignIn(_)) => {}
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
        .ok_or(SessionError::Own(AcpError::Timeout("initialize")))?
        .map_err(|e| SessionError::Own(AcpError::Agent(e.message)))?;
    let version = response.protocol_version.as_u16();
    shared.core.state().caps.learn_initialize(&response);
    shared.core.emit(Event::Capabilities);
    if version != ProtocolVersion::V1.as_u16() {
        return Err(SessionError::Own(AcpError::Version(version)));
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
            // The agent replays the whole conversation while it loads, so what the thread showed goes first.
            shared.core.update(|state| {
                state.session = Some(session.clone());
                vec![Update::Clear]
            });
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
            return Err(SessionError::Own(AcpError::Timeout(method)));
        }
    };
    let (session, modes, options) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            shared.core.state().session = None;
            if error.code == acp::ErrorCode::AuthRequired {
                shared.core.fail(SessionError::SignIn(None));
                return Err(SessionError::SignIn(None));
            }
            return Err(SessionError::Own(AcpError::Agent(error.message)));
        }
    };
    shared.core.update(|state| {
        let State { mapper, caps, .. } = state;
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
    });
    shared.core.emit(Event::Capabilities);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
            SessionError::Own(AcpError::Timeout("initialize")).to_string(),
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
}
