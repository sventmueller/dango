//! A running `claude` process: frames in, frames out, the thread it fills and the requests either side waits on.
//!
//! Everything that reads or writes the pipes runs on threads of its own; the methods only queue a line or take a
//! short lock, so the UI never waits for the CLI. Control requests the app sends expire on the app's timer thread
//! (`ide_core::timer`) when the CLI does not answer in time.

mod background;
mod dialogs;
mod ending;
mod error;
mod reply;
mod submission;

use std::collections::HashMap;
use std::io::BufReader;
use std::path::PathBuf;
use std::process::ChildStdout;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use ide_agent_core::{Acceptance, AgentError, AgentSession, Core, END_GRACE, Prompts, WriteError, Writer};
use ide_core::LockIgnoringPoison;
use ide_core::explain::Explain;
use ide_core::path_map::PathMap;
use ide_process::{ProcessId, Supervisor};
use ide_thread::{Answer as QuestionAnswer, Decision, PermissionRequest, Thread, Update, UserMessage};
use serde_json::{Value, json};

use crate::capabilities::Capabilities;
use crate::control::{
    self, Answer, AnswerFrame, Backgrounded, ContextCount, ContextUsage, ControlError, Incoming, InitializeResult,
    InterruptResult, PermissionAnswer, PermissionAsk, PlanAnswer, PlanFrame, RemoteControlResult, Request,
    RewindResult, TaskOutput, UsageReport,
};
use crate::input;
use crate::launch::Launch;
use crate::mapping::{self, Mapper};
use crate::modes::{Effort, PermissionMode};
use crate::protocol::{self, ControlResponse, Message, Outcome, System};

pub use reply::Reply;

/// The longest line of the CLI's output that is read; a longer one is skipped, so that it costs neither the memory
/// nor the session. Frames with pictures stay well below it.
pub(crate) const LINE_LIMIT: usize = 64 * 1024 * 1024;

/// Words in the CLI's output that mean it has no usable sign-in.
const SIGN_IN_HINTS: [&str; 3] = ["Not logged in", "Please run /login", "Invalid API key"];

/// What a session tells the UI, on the session's reader thread: never `StreamGap`, `StreamResumed`, `McpChanged`,
/// `Login` or `McpLogin`. After `RemoteControl` read the connection with `Session::remote_control`.
pub type Event = ide_agent_core::Event<SessionError>;

/// Where the session stands with Remote Control, which continues it on claude.ai and in the Claude apps.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum RemoteControl {
    /// The CLI does not offer it, or has not said yet.
    #[default]
    Unavailable,
    /// Not connected.
    Off,
    Connecting,
    /// Connected; the session's page on claude.ai.
    Connected(String),
    /// The connection failed or broke off; why.
    Failed(String),
}

/// Why a session cannot do what was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionError {
    NotFound(PathBuf),
    Start(String),
    /// The CLI has no usable sign-in; the user signs in by running `claude` in a terminal, never through the app.
    SignInRequired(String),
    /// The CLI refused a guarded rewind (`Launch::rewind`) and ended; the same rewind fails again, so the session is
    /// resumed without `resume_at`, `resume_drops_turn` and `fork_session`.
    RewindRejected(String),
    /// The CLI has no request with this id waiting for an answer.
    UnknownRequest(String),
    /// The process has ended.
    Closed,
    /// The CLI stopped reading what the app writes to it.
    Congested,
    /// A control request whose answer nobody waits for, such as stopping the turn, did not go through.
    Control(ControlError),
}

impl ide_agent_core::Failure for SessionError {
    fn kind(&self) -> ide_agent_core::FailureKind {
        use ide_agent_core::FailureKind;
        match self {
            SessionError::NotFound(_) => FailureKind::NotFound,
            SessionError::Start(why) => FailureKind::Start(why.clone()),
            SessionError::SignInRequired(why) => FailureKind::SignIn(Some(why.clone())),
            SessionError::RewindRejected(why) => FailureKind::RewindRejected(why.clone()),
            _ => FailureKind::Other,
        }
    }

    fn error_kind(&self) -> ide_agent_core::ErrorKind {
        use ide_agent_core::ErrorKind;
        match self {
            SessionError::Closed | SessionError::Control(ControlError::Closed) => ErrorKind::Closed,
            SessionError::Control(ControlError::Timeout) => ErrorKind::Timeout,
            SessionError::Control(ControlError::Refused(_)) => ErrorKind::Refused,
            _ => ErrorKind::Failed,
        }
    }
}

ide_agent_core::from_start_error!(SessionError);

/// How many lines may wait for the CLI to read them; more mean it hangs, and the app says so instead of piling up.
const WRITE_QUEUE: usize = 256;

type After = Box<dyn FnOnce(&Value, &mut State) -> Vec<Update> + Send>;

struct Pending {
    reply: reply::Answering,
    after: Option<After>,
}

struct State {
    mapper: Mapper,
    thread: Arc<Thread>,
    asks: HashMap<String, PermissionAsk>,
    capabilities: Capabilities,
    /// The CLI refused `get_context_usage`, so it is not asked after turns any more.
    context_refused: bool,
    remote: RemoteControl,
    /// The connection the latest `remote_control` answer opened, which `bridge_state` frames name.
    remote_epoch: Option<u64>,
    /// The page of the latest connection, kept for when it recovers.
    remote_url: Option<String>,
    /// Counts `remote_control` requests, so that only the latest answer counts.
    remote_asked: u64,
    prompts: Prompts,
}

ide_agent_core::session_state!(State);

struct Shared {
    core: Core<State, SessionError>,
    writer: Writer,
    pending: Mutex<HashMap<String, Pending>>,
    next: AtomicU64,
    sign_in_reported: AtomicBool,
    /// Events that wait until the state lock is released.
    later: Mutex<Vec<Event>>,
    /// The paths of a workspace on another machine, where the CLI runs.
    there: Option<PathMap>,
    /// The longest any control request waits for its answer, in place of its own timeout.
    control_timeout: Option<Duration>,
    /// When the session moves foreground work to the background (`Launch::background_after`).
    background_after: Option<Duration>,
    /// Where the traffic with the CLI is recorded (`Launch::record_traffic`).
    recorder: Option<Arc<crate::record::Recorder>>,
}

/// A running Claude session; clones share it. It runs until `stop`, `close_input` or the supervisor ends it.
#[derive(Clone)]
pub struct Session {
    shared: Arc<Shared>,
}

impl Session {
    /// Starts `claude` as `launch` describes, filling `thread`, and sends `initialize`.
    pub fn start(
        supervisor: &Supervisor,
        launch: &Launch,
        thread: Thread,
        sink: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Session, SessionError> {
        let started = ide_agent_core::spawn(supervisor, &launch.executable, launch.command(), "claude")?;
        let (writer, queue) = Writer::new(WRITE_QUEUE);
        let state = State::new(launch, thread);
        let shared = Arc::new(Shared {
            core: Core::new("claude", supervisor, started.id, started.stderr, state, sink),
            writer,
            pending: Mutex::new(HashMap::new()),
            next: AtomicU64::new(1),
            sign_in_reported: AtomicBool::new(false),
            later: Mutex::new(Vec::new()),
            there: launch.there.clone(),
            control_timeout: launch.control_timeout,
            background_after: launch.background_after,
            recorder: launch.record_traffic.as_deref().and_then(|dir| {
                let name = (launch.session_id.as_ref().or(launch.resume.as_ref()))
                    .map_or_else(crate::record::launch_name, Clone::clone);
                crate::record::Recorder::open(dir, &name)
            }),
        });
        let weak = Arc::downgrade(&shared);
        supervisor.on_stop(started.id, move || {
            if let Some(shared) = weak.upgrade() {
                shared.close_writer();
            }
        });
        if let Err(e) = spawn_threads(&shared, started.stdin, queue, started.stdout) {
            supervisor.stop(started.id, END_GRACE);
            return Err(SessionError::Start(e.to_string()));
        }
        let session = Session { shared };
        session.initialize(launch);
        if launch.resume.is_some() {
            drop(session.usage());
        }
        Ok(session)
    }

    fn initialize(&self, launch: &Launch) {
        let request = Request::Initialize {
            per_task_stop: true,
            progress_summaries: launch.progress_summaries,
            forward_subagent_text: launch.forward_subagent_text,
        };
        let weak = Arc::downgrade(&self.shared);
        let remote = launch.remote_control;
        let launched = launch.model.clone();
        let reply: Reply<InitializeResult> = self.request(
            request,
            Some(Box::new(move |payload, state| {
                let Ok(result) = InitializeResult::read(payload.clone()) else {
                    return Vec::new();
                };
                state.capabilities.learn_initialize(&result);
                if let Some(shared) = weak.upgrade() {
                    shared.emit_later(Event::Capabilities);
                    if result.signed_out() {
                        shared.sign_in_required("Not logged in".into());
                    }
                    if result.remote_control_offered() {
                        state.remote = RemoteControl::Off;
                        if remote.unwrap_or_else(|| result.remote_control_at_start()) {
                            shared.ask_remote(state, true);
                        }
                        shared.emit_later(Event::RemoteControl);
                    }
                }
                let mut updates = vec![result.billing()];
                if state.thread.model().is_none() {
                    let model = crate::capabilities::opening_model(&result, launched.as_deref());
                    updates.extend(model.map(Update::Model));
                }
                updates
            })),
        );
        let weak = Arc::downgrade(&self.shared);
        reply.then(move |result| {
            if let (Err(ControlError::Timeout), Some(shared)) = (result, weak.upgrade()) {
                shared
                    .core
                    .emit(Event::Failed(SessionError::Start(ControlError::Timeout.explain())));
            }
        });
    }

    /// Sends `message` as a new prompt and returns the CLI's id for it, which rewinding names.
    pub fn send(&self, message: UserMessage) -> Result<String, SessionError> {
        if self.shared.core.is_ended() {
            return Err(SessionError::Closed);
        }
        let uuid = message.goes_as().map_or_else(input::uuid, str::to_owned);
        let line = input::user_frame(&message, &uuid, self.shared.there.as_ref()).to_string();
        let changes = self
            .shared
            .lock_state()
            .submit(message, &uuid, || self.shared.write_line(line))?;
        self.shared.core.emit_changes(changes);
        Ok(uuid)
    }

    pub fn answer(&self, request_id: &str, answer: PermissionAnswer) -> Result<(), SessionError> {
        self.settle(request_id, |ask| {
            let answer = answer.offered_by(ask);
            let decision = match &answer {
                PermissionAnswer::Allow { updated_input, always } => Decision::Allowed {
                    always: !always.is_empty(),
                    edited: updated_input.as_ref().is_some_and(|input| *input != ask.input),
                },
                PermissionAnswer::Deny { message, .. } => Decision::Denied {
                    message: Some(message.clone()),
                },
            };
            (answer.payload(ask), decision)
        })
    }

    /// Answers the AskUserQuestion request `request_id`; several labels of one question are joined by a comma.
    pub fn answer_questions(&self, request_id: &str, answers: Vec<QuestionAnswer>) -> Result<(), SessionError> {
        self.settle(request_id, |ask| {
            let pairs: Vec<(String, String)> = answers.iter().map(|a| (a.question.clone(), a.answer.clone())).collect();
            let allow = PermissionAnswer::Allow {
                updated_input: Some(control::question_answer(&ask.input, &pairs)),
                always: Vec::new(),
            };
            (allow.payload(ask), Decision::Answered(answers.clone()))
        })
    }

    /// Answers the plan of the ExitPlanMode request `request_id`.
    pub fn answer_plan(&self, request_id: &str, answer: PlanAnswer) -> Result<(), SessionError> {
        self.settle(request_id, |ask| (answer.permission().payload(ask), answer.decision()))
    }

    fn settle(
        &self,
        request_id: &str,
        f: impl FnOnce(&PermissionAsk) -> (Value, Decision),
    ) -> Result<(), SessionError> {
        let changes = {
            let mut state = self.shared.lock_state();
            let Some(ask) = state.asks.get(request_id) else {
                return Err(SessionError::UnknownRequest(request_id.to_string()));
            };
            let (payload, decision) = f(ask);
            self.shared.write(&control::success_frame(request_id, payload))?;
            state.asks.remove(request_id);
            let updates = state.mapper.decided(request_id, decision);
            Arc::make_mut(&mut state.thread).apply_all(updates)
        };
        self.shared.core.emit_changes(changes);
        Ok(())
    }

    /// Stops the current turn; background tasks keep running.
    pub fn interrupt(&self) -> Reply<InterruptResult> {
        self.request(Request::Interrupt, None)
    }

    pub fn set_permission_mode(&self, mode: PermissionMode) -> Reply<()> {
        let name = mode.as_str().to_string();
        self.request(
            Request::SetPermissionMode(mode),
            Some(Box::new(move |_, _| vec![Update::Mode(name)])),
        )
    }

    /// Changes the model for the following turns; `None` returns to the default.
    pub fn set_model(&self, model: Option<&str>) -> Reply<()> {
        let update = model.map(|m| Update::Model(m.to_string()));
        self.request(
            Request::SetModel(model.map(str::to_string)),
            Some(Box::new(move |_, _| update.into_iter().collect())),
        )
    }

    /// Changes the reasoning effort of the running session.
    pub fn set_effort(&self, level: Effort) -> Reply<()> {
        let name = level.as_str().to_string();
        self.request(
            Request::SetEffort(level),
            Some(Box::new(move |_, _| vec![Update::Effort(Some(name))])),
        )
    }

    /// Stops one background task or subagent.
    pub fn stop_task(&self, task_id: &str) -> Reply<()> {
        self.request(Request::StopTask(task_id.to_string()), None)
    }

    /// Moves the foreground task of `tool_use_id`, or all of them, to the background; tells whether any moved.
    pub fn background(&self, tool_use_id: Option<&str>) -> Reply<Backgrounded> {
        self.request(Request::BackgroundTasks(tool_use_id.map(str::to_string)), None)
    }

    /// Where the session stands with Remote Control.
    pub fn remote_control(&self) -> RemoteControl {
        self.shared.lock_state().remote.clone()
    }

    /// Connects the session to Remote Control or ends that, when the CLI offers it.
    pub fn set_remote_control(&self, on: bool) {
        {
            let mut state = self.shared.lock_state();
            if state.remote == RemoteControl::Unavailable {
                return;
            }
            self.shared.ask_remote(&mut state, on);
        }
        self.shared.core.emit(Event::RemoteControl);
    }

    /// Reads the end of a shell or monitor task's output and keeps it on the thread's background item.
    pub fn task_output(&self, task_id: &str) -> Reply<TaskOutput> {
        let task = task_id.to_string();
        self.request(
            Request::GetTaskOutput(task_id.to_string()),
            Some(Box::new(move |payload, state| {
                match TaskOutput::read(payload.clone()) {
                    Ok(output) => state.mapper.task_output(&task, &output),
                    Err(_) => Vec::new(),
                }
            })),
        )
    }

    /// Reads what fills the context window, counted as `count` says, and keeps it on the thread as its breakdown.
    /// The session asks for an estimate after every turn itself.
    pub fn context_usage(&self, count: ContextCount) -> Reply<ContextUsage> {
        self.request(Request::GetContextUsage { count }, Some(context_after(count)))
    }

    /// Reads the session's cost and the plan's usage windows; experimental in the CLI. The session's totals in the
    /// answer tell a resumed session what its next turn costs.
    pub fn usage(&self) -> Reply<UsageReport> {
        let prompts = self.shared.lock_state().mapper.prompts();
        self.request(
            Request::GetUsage,
            Some(Box::new(move |payload, state| {
                if let Ok(report) = <UsageReport as Answer>::read(payload.clone()) {
                    state.mapper.baseline(&report, prompts);
                }
                Vec::new()
            })),
        )
    }

    /// Restores the files the file tools changed since the user message `user_message_id`; experimental in the CLI
    /// and only with `Launch::file_checkpoints`.
    pub fn rewind_files(&self, user_message_id: &str) -> Reply<RewindResult> {
        self.rewind(user_message_id, false)
    }

    /// What [`Session::rewind_files`] would restore, without restoring it.
    pub fn preview_rewind(&self, user_message_id: &str) -> Reply<RewindResult> {
        self.rewind(user_message_id, true)
    }

    fn rewind(&self, user_message_id: &str, dry_run: bool) -> Reply<RewindResult> {
        let user_message_id = user_message_id.to_string();
        self.request(
            Request::RewindFiles {
                user_message_id,
                dry_run,
            },
            None,
        )
    }

    fn request<T: Answer>(&self, request: Request, after: Option<After>) -> Reply<T> {
        self.shared.request(request, after)
    }

    ide_agent_core::core_facade!(shared.core, capabilities: Capabilities);

    /// The supervisor's handle for this CLI process.
    pub fn process_id(&self) -> ProcessId {
        self.shared.core.process()
    }

    /// Whether the latest state allows closing the CLI and resuming later.
    pub fn can_park(&self) -> bool {
        let state = self.shared.lock_state();
        !self.is_ended()
            && state.thread.session().is_some()
            && state.thread.status() == ide_thread::Status::Idle
            && state.asks.is_empty()
            && state.thread.pending_requests().is_empty()
            && matches!(state.remote, RemoteControl::Unavailable | RemoteControl::Off)
            && state.thread.subagents().iter().all(|task| task.status.is_final())
            && state.thread.background().iter().all(|task| task.status.is_final())
    }

    /// Checks for work in the live process tree, including commands Claude has not reported.
    pub fn has_process_work(&self) -> bool {
        self.shared.core.supervisor().agent_has_work(self.shared.core.process())
    }

    /// Closes the CLI's input; it finishes what it has and ends.
    pub fn close_input(&self) {
        self.shared.close_writer();
    }

    /// Tells a refusal, timeout or loss of the control request `reply` answers as the session's failure, unless the
    /// session ends meanwhile; for a request whose answer nobody waits for.
    pub fn report<T: Answer + 'static>(&self, reply: Reply<T>) {
        self.shared.report(reply);
    }
}

impl AgentSession for Session {
    ide_agent_core::core_calls!(shared.core);

    fn is_ready(&self) -> bool {
        !self.is_ended()
    }

    fn submit(&self, message: UserMessage) -> Result<Option<String>, AgentError> {
        self.send(message).map(Some).map_err(|e| AgentError::explained(&e))
    }

    fn handed(&self) -> Option<String> {
        self.shared.lock_state().prompts.newest().map(str::to_owned)
    }

    fn acceptance(&self, key: &str) -> Acceptance {
        self.shared.lock_state().prompts.get(key)
    }

    fn prompt_id(&self) -> Option<String> {
        Some(input::uuid())
    }

    fn cancel(&self) {
        let idle = self.shared.lock_state().thread.status() == ide_thread::Status::Idle;
        let reply = self.interrupt();
        // The user may stop an idle session, which the CLI need not accept; only a running turn's refusal matters.
        if idle {
            reply.then(drop);
        } else {
            self.shared.report(reply);
        }
    }

    /// Ends the process in the background: input closed, then SIGTERM and SIGKILL to its group after `grace` each.
    fn stop(&self, grace: Duration) {
        self.shared.core.stop(grace);
    }

    fn answer_permission(&self, request: &PermissionRequest, answer: PermissionAnswer) -> Result<(), AgentError> {
        self.answer(&request.request_id, answer)
            .map_err(|e| AgentError::explained(&e))
    }

    fn answer_questions(&self, request: &str, answers: Vec<QuestionAnswer>) -> Result<(), AgentError> {
        Session::answer_questions(self, request, answers).map_err(|e| AgentError::explained(&e))
    }

    fn answer_plan(&self, request: &str, answer: PlanAnswer) -> Result<(), AgentError> {
        Session::answer_plan(self, request, answer).map_err(|e| AgentError::explained(&e))
    }

    fn stop_task(&self, task: &str) -> bool {
        if self.is_ended() {
            return false;
        }
        self.shared.report(Session::stop_task(self, task));
        true
    }

    fn set_model(&self, model: &str) -> Result<(), AgentError> {
        if self.is_ended() {
            return Err(AgentError::explained(&SessionError::Closed));
        }
        self.shared.report(Session::set_model(self, Some(model)));
        Ok(())
    }
}

fn spawn_threads(
    shared: &Arc<Shared>,
    stdin: std::process::ChildStdin,
    queue: std::sync::mpsc::Receiver<Vec<u8>>,
    stdout: ChildStdout,
) -> std::io::Result<()> {
    let recorder = shared.recorder.clone();
    std::thread::Builder::new()
        .name("claude-writer".into())
        .spawn(move || {
            ide_core::priority::set_qos(ide_core::priority::Qos::UserInitiated);
            match recorder {
                Some(recorder) => {
                    let input = crate::record::Recording {
                        inner: stdin,
                        recorder,
                        line: Vec::new(),
                    };
                    ide_agent_core::writer::write_all(input, &queue, "claude");
                }
                None => ide_agent_core::writer::write_all(stdin, &queue, "claude"),
            }
        })?;
    let reader = shared.clone();
    let spawned = std::thread::Builder::new().name("claude-reader".into()).spawn(move || {
        ide_core::priority::set_qos(ide_core::priority::Qos::UserInitiated);
        let read = || reader.read(stdout);
        ide_core::panic::contain("claude: reading from the CLI", read, || reader.end_after_panic());
    });
    if let Err(error) = spawned {
        shared.close_writer();
        return Err(error);
    }
    Ok(())
}

/// The mapper for a session `launch` starts; a resumed session's totals are not known yet.
fn mapper_for(launch: &Launch) -> Mapper {
    let mut mapper = Mapper::new();
    if launch.resume.is_some() {
        mapper.resumed();
    }
    mapper
}

/// Keeps a `get_context_usage` answer on the thread.
fn context_after(count: ContextCount) -> After {
    Box::new(move |payload, state| match ContextUsage::read(payload.clone()) {
        Ok(usage) => state.mapper.context(&usage, count, SystemTime::now()),
        Err(_) => Vec::new(),
    })
}

impl Shared {
    /// Sends `request`; its answer, the refusal, the timeout or the end of the session reaches the reply once.
    fn request<T: Answer>(self: &Arc<Self>, request: Request, after: Option<After>) -> Reply<T> {
        let id = format!("req-{}", self.next.fetch_add(1, Ordering::Relaxed));
        let (answering, reply) = reply::pair();
        if self.core.is_ended() {
            answering.answer(Err(ControlError::Closed));
            return reply;
        }
        self.lock_pending().insert(
            id.clone(),
            Pending {
                reply: answering,
                after,
            },
        );
        if let Err(error) = self.write(&request.frame(&id)) {
            let pending = self.lock_pending().remove(&id);
            if let Some(pending) = pending {
                pending.reply.answer(Err(match error {
                    SessionError::Congested => ControlError::Congested,
                    _ => ControlError::Closed,
                }));
            }
            return reply;
        }
        let timeout = self
            .control_timeout
            .map_or(request.timeout(), |most| most.min(request.timeout()));
        let shared = Arc::downgrade(self);
        ide_core::timer::after(timeout, move || {
            if let Some(shared) = shared.upgrade() {
                shared.expire(&id);
            }
        });
        reply
    }

    /// Tells the failure of the control request `reply` answers, unless the session ends meanwhile.
    fn report<T: Answer + 'static>(self: &Arc<Self>, reply: Reply<T>) {
        let weak = Arc::downgrade(self);
        reply.then(move |result| {
            if let (Err(error), Some(shared)) = (result, weak.upgrade())
                && !shared.core.is_ended()
                && !shared.core.is_stopping()
            {
                shared.core.fail(SessionError::Control(error));
            }
        });
    }

    /// Asks after a turn how full the context window is, unless the CLI refused before or the session ends.
    fn ask_context(self: &Arc<Self>) {
        if self.lock_state().context_refused || self.core.is_ended() || self.core.is_stopping() {
            return;
        }
        let count = ContextCount::Estimated;
        let reply: Reply<ContextUsage> = self.request(Request::GetContextUsage { count }, Some(context_after(count)));
        let weak = Arc::downgrade(self);
        reply.then(move |result| {
            if let (Err(ControlError::Refused(_)), Some(shared)) = (result, weak.upgrade()) {
                shared.lock_state().context_refused = true;
            }
        });
    }

    /// Sends `remote_control`; the answer moves `state.remote` on in the order the CLI wrote it, unless a later
    /// request overtook it.
    fn ask_remote(self: &Arc<Self>, state: &mut State, on: bool) {
        state.remote_asked += 1;
        let asked = state.remote_asked;
        state.remote = if on {
            RemoteControl::Connecting
        } else {
            RemoteControl::Off
        };
        let weak = Arc::downgrade(self);
        let after: After = Box::new(move |payload, state| {
            if state.remote_asked != asked || state.remote == RemoteControl::Unavailable || !on {
                return Vec::new();
            }
            state.remote = match RemoteControlResult::read(payload.clone()) {
                Ok(RemoteControlResult {
                    session_url: Some(url),
                    bridge_epoch,
                }) => {
                    state.remote_epoch = bridge_epoch;
                    state.remote_url = Some(url.clone());
                    RemoteControl::Connected(url)
                }
                Ok(_) => RemoteControl::Failed("no session page".into()),
                Err(error) => RemoteControl::Failed(error.to_string()),
            };
            if let Some(shared) = weak.upgrade() {
                shared.emit_later(Event::RemoteControl);
            }
            Vec::new()
        });
        let reply: Reply<RemoteControlResult> = self.request(Request::RemoteControl(on), Some(after));
        let weak = Arc::downgrade(self);
        reply.then(move |result| {
            let (Err(error), Some(shared)) = (result, weak.upgrade()) else {
                return;
            };
            {
                let mut state = shared.lock_state();
                if state.remote_asked != asked || state.remote == RemoteControl::Unavailable {
                    return;
                }
                state.remote = RemoteControl::Failed(error.to_string());
            }
            shared.core.emit(Event::RemoteControl);
        });
    }

    /// Follows a `bridge_state` frame: a connection that breaks off is failed, one that recovers connected again.
    fn bridge_state(&self, state: &mut State, frame: &str, epoch: Option<u64>, detail: Option<&String>) {
        let current = epoch.is_none() || epoch == state.remote_epoch;
        let next = match (&state.remote, frame) {
            (RemoteControl::Connected(_), "failed" | "policy_disabled") if current => {
                RemoteControl::Failed(detail.cloned().unwrap_or_else(|| frame.to_string()))
            }
            (RemoteControl::Failed(_), "connected") if current => match &state.remote_url {
                Some(url) => RemoteControl::Connected(url.clone()),
                None => return,
            },
            _ => return,
        };
        state.remote = next;
        self.emit_later(Event::RemoteControl);
    }

    fn lock_state(&self) -> MutexGuard<'_, State> {
        self.core.state()
    }

    fn lock_pending(&self) -> MutexGuard<'_, HashMap<String, Pending>> {
        self.pending.lock_ignoring_poison()
    }

    fn write(&self, frame: &Value) -> Result<(), SessionError> {
        self.write_line(frame.to_string())
    }

    fn close_writer(&self) {
        self.core.set_stopping();
        self.writer.close();
    }

    fn write_line(&self, line: String) -> Result<(), SessionError> {
        let mut bytes = line.into_bytes();
        bytes.push(b'\n');
        self.writer.send(bytes).map_err(|error| match error {
            WriteError::Congested => SessionError::Congested,
            WriteError::Closed => SessionError::Closed,
        })
    }

    /// Queues `event` for after the state lock is released.
    fn emit_later(&self, event: Event) {
        self.later.lock_ignoring_poison().push(event);
    }

    fn flush_later(&self) {
        let events = std::mem::take(&mut *self.later.lock_ignoring_poison());
        for event in events {
            self.core.emit(event);
        }
    }

    fn sign_in_required(&self, why: String) {
        if !self.sign_in_reported.swap(true, Ordering::SeqCst) {
            self.emit_later(Event::Failed(SessionError::SignInRequired(why)));
        }
    }

    /// Withdraws the request `id` when it still waits for its answer, and tells its reply so.
    fn expire(&self, id: &str) {
        let pending = self.lock_pending().remove(id);
        if let Some(pending) = pending {
            let _ = self.write(&control::cancel_frame(id));
            pending.reply.answer(Err(ControlError::Timeout));
        }
    }

    fn read(self: &Arc<Self>, stdout: ChildStdout) {
        let mut reader = BufReader::with_capacity(256 * 1024, stdout);
        ide_agent_core::lines::read_lines(&mut reader, LINE_LIMIT, "claude", |text| {
            if let Some(recorder) = &self.recorder {
                recorder.record(crate::record::Direction::In, text);
            }
            match protocol::parse(text.trim_end()) {
                Ok(Message::Malformed(frame)) => {
                    let kind = frame.get("type").and_then(Value::as_str).unwrap_or_default();
                    ide_core::diag::report("claude: a frame that does not fit its type", kind);
                    self.handle(Message::Malformed(frame));
                }
                Ok(message) => self.handle(message),
                Err(error) => ide_core::diag::report("claude: a line that is not a frame", error.0),
            }
            self.flush_later();
        });
        self.finish();
    }

    fn handle(self: &Arc<Self>, message: Message) {
        match message {
            Message::ControlResponse(response) => self.answered(response),
            Message::ControlRequest { request_id, request } => self.incoming(&request_id, &request),
            Message::ControlCancel { request_id } => {
                let changes = {
                    let mut state = self.lock_state();
                    state.asks.remove(&request_id);
                    let updates = state.mapper.withdrawn(&request_id);
                    Arc::make_mut(&mut state.thread).apply_all(updates)
                };
                self.core.emit_changes(changes);
            }
            other => {
                let now = SystemTime::now();
                let (changes, taken) = {
                    let mut state = self.lock_state();
                    let taken = state.shows(&other);
                    match &other {
                        Message::System(System::Init(init)) => {
                            state.capabilities.learn_init(init);
                            self.emit_later(Event::Capabilities);
                        }
                        Message::System(System::BridgeState {
                            state: frame,
                            epoch,
                            detail,
                        }) => {
                            self.bridge_state(&mut state, frame, *epoch, detail.as_ref());
                        }
                        Message::System(System::CommandsChanged(commands)) => {
                            state.capabilities.slash_commands = commands
                                .iter()
                                .filter_map(|c| c.get("name").and_then(Value::as_str).map(str::to_string))
                                .collect();
                            self.emit_later(Event::Capabilities);
                        }
                        Message::Assistant(a) => {
                            if let Some(why) = mapping::sign_in_problem(a) {
                                self.sign_in_required(why);
                            }
                        }
                        Message::Result(r) => {
                            if let Some(why) = mapping::rewind_rejected(r) {
                                self.core.set_stopping();
                                self.emit_later(Event::Failed(SessionError::RewindRejected(why)));
                            }
                        }
                        _ => {}
                    }
                    let updates = state.mapper.map(&other, now);
                    let state = &mut *state;
                    state.asks.retain(|request, _| state.mapper.asking(request));
                    (Arc::make_mut(&mut state.thread).apply_all(updates), taken)
                };
                if taken && changes.is_empty() {
                    self.core.emit(Event::Changed(changes));
                } else {
                    self.core.emit_changes(changes);
                }
                self.keep_turn_free(&other);
                if matches!(other, Message::Result(_)) {
                    self.ask_context();
                }
            }
        }
    }

    fn answered(&self, response: ControlResponse) {
        let Some(pending) = self.lock_pending().remove(&response.request_id) else {
            return;
        };
        if response.subtype != Outcome::Success {
            let why = response.error.unwrap_or_else(|| response.subtype.as_str().to_string());
            pending.reply.answer(Err(ControlError::Refused(why)));
            return;
        }
        let payload = response.response.unwrap_or_else(|| json!({}));
        if let Some(after) = pending.after {
            let changes = {
                let mut state = self.lock_state();
                let updates = after(&payload, &mut state);
                Arc::make_mut(&mut state.thread).apply_all(updates)
            };
            self.core.emit_changes(changes);
        }
        pending.reply.answer(Ok(payload));
    }

    fn incoming(&self, request_id: &str, body: &Value) {
        match Incoming::read(body) {
            Incoming::CanUseTool(ask) => {
                let changes = {
                    let mut state = self.lock_state();
                    let updates = state.mapper.permission(request_id, &ask, SystemTime::now());
                    state.asks.insert(request_id.to_string(), *ask);
                    Arc::make_mut(&mut state.thread).apply_all(updates)
                };
                self.core.emit_changes(changes);
            }
            Incoming::HookCallback { callback_id, input } => {
                let frame = match crate::hooks::hook_answer(&callback_id, &input) {
                    Some(answer) => control::success_frame(request_id, answer),
                    None => control::error_frame(request_id, &format!("unknown hook: {callback_id}")),
                };
                let _ = self.write(&frame);
            }
            Incoming::UnreadableAsk { error, tool_use_id } => {
                ide_core::diag::report("claude: a permission request that does not fit its type", &error);
                let _ = self.write(&control::success_frame(
                    request_id,
                    control::unreadable_ask_payload(&tool_use_id),
                ));
                self.core
                    .apply(vec![Mapper::unreadable_permission(&error, SystemTime::now())]);
            }
            // Requests the app does not serve, such as dialogs, are refused rather than allowed.
            Incoming::Other { subtype } => {
                let _ = self.write(&control::error_frame(
                    request_id,
                    &format!("unsupported control request: {subtype}"),
                ));
            }
        }
    }

    fn finish(&self) {
        if !self.core.begin_end() {
            return;
        }
        self.writer.close();
        let pending: Vec<Pending> = self.lock_pending().drain().map(|(_, pending)| pending).collect();
        for pending in pending {
            pending.reply.answer(Err(ControlError::Closed));
        }
        self.core.await_stderr();
        let stderr = self.core.stderr();
        let updates = {
            let mut state = self.lock_state();
            state.asks.clear();
            state.remote = RemoteControl::Unavailable;
            let now = SystemTime::now();
            let mut updates = state.mapper.ended(now);
            if !self.core.is_stopping() {
                let last = stderr.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default();
                updates.extend(state.mapper.exited(last, now));
            }
            updates
        };
        self.core.apply(updates);
        if let Some(hint) = SIGN_IN_HINTS.iter().find(|hint| stderr.contains(*hint)) {
            self.sign_in_required((*hint).to_string());
        }
        self.flush_later();
        self.core.emit(Event::Ended { stderr });
    }
}
