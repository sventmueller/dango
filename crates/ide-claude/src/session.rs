//! A running `claude` process: frames in, frames out, the thread it fills and the requests either side waits on.
//!
//! Everything that reads or writes the pipes runs on threads of its own; the methods only queue a line or take a
//! short lock, so the UI never waits for the CLI. Control requests the app sends expire on the app's timer thread
//! (`ide_core::timer`) when the CLI does not answer in time.

mod background;
mod dialogs;
mod ending;
mod error;
mod extras;
mod submission;

use std::collections::HashMap;
use std::io::BufReader;
use std::process::ChildStdout;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use ide_agent_core::{
    AgentError, AgentSession, Answering, Callback, Cause, Core, Joined, Joining, ModelSwitch, PlanAnswers, PromptSigns,
    Prompts, QuestionAnswers, RemoteControl, TaskStops, WriteError, Writer,
};
use ide_core::LockIgnoringPoison;
use ide_core::explain::Explain;
use ide_process::{ProcessId, Supervisor};
use ide_remote::path_map::PathMap;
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

use error::report;
pub use error::{ClaudeError, SessionError};

/// The answer to a control request, once it comes. A callback runs without a thread of its own: on the session's
/// reader thread when the CLI answers, on the app's timer thread when the request times out or was answered already,
/// so it must not block.
pub type Reply<T> = ide_agent_core::Reply<T, ControlError>;

/// The longest line of the CLI's output that is read; a longer one is skipped, so that it costs neither the memory
/// nor the session. Frames with pictures stay well below it.
pub(crate) const LINE_LIMIT: usize = 64 * 1024 * 1024;

/// What a session tells the UI, on the session's reader thread: never `StreamGap`, `StreamResumed`, `McpChanged`,
/// `Login` or `McpLogin`. After `RemoteControl` read the connection with `Session::remote_control`.
pub type Event = ide_agent_core::Event<SessionError>;

/// How many lines may wait for the CLI to read them; more mean it hangs, and the app says so instead of piling up.
const WRITE_QUEUE: usize = 256;

type After = Box<dyn FnOnce(&Value, &mut State) -> Vec<Update> + Send>;

struct Pending {
    reply: Answering<ControlError>,
    after: Option<After>,
}

struct State {
    mapper: Mapper,
    thread: Arc<Thread>,
    capabilities: Capabilities,
    /// The CLI refused `get_context_usage`, so it is not asked after turns any more.
    context_refused: bool,
    remote: RemoteControl,
    remote_chosen: Option<bool>,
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
            return Err(shared.core.not_started(e));
        }
        let session = Session { shared };
        session.initialize(launch);
        if launch.resume.is_some() {
            session
                .shared
                .watch("asking what the resumed session cost so far", session.usage());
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
                let result = match InitializeResult::read(payload.clone()) {
                    Ok(result) => result,
                    Err(error) => {
                        ide_core::diag::report("claude: reading what the CLI offers", error);
                        return Vec::new();
                    }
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
            match (result, weak.upgrade()) {
                (Err(ControlError::Timeout), Some(shared)) => {
                    shared.core.emit(Event::Failed(SessionError::NotStarted(Cause::said(
                        ControlError::Timeout.explain(),
                    ))));
                }
                // The session's own end tells of a CLI that ended.
                (Ok(_) | Err(ControlError::Closed), _) => {}
                (Err(why), _) => ide_core::diag::report("claude: asking what the CLI offers", why),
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
        self.shared.core.try_change(|state| {
            let updates = state.submit(message, &uuid, || self.shared.write_line(line))?;
            Ok::<_, SessionError>((updates, ()))
        })?;
        Ok(uuid)
    }

    pub fn answer(&self, request_id: &str, answer: PermissionAnswer) -> Result<(), SessionError> {
        let mut allowed = None;
        self.settle(request_id, |ask| {
            let answer = answer.offered_by(ask);
            if matches!(answer, PermissionAnswer::Allow { .. }) {
                allowed = Some(ask.tool_use_id.clone());
            }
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
        })?;
        if let Some(call) = allowed {
            self.shared.keep_turn_free_of(&call);
        }
        Ok(())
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
        self.shared.core.try_change(|state| {
            let Some(ask) = state.mapper.asked(request_id) else {
                return Err(SessionError::UnknownRequest(request_id.to_string()));
            };
            let (payload, decision) = f(ask);
            self.shared.write(&control::success_frame(request_id, payload))?;
            Ok((state.mapper.decided(request_id, decision), ()))
        })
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

    pub fn remote_control(&self) -> RemoteControl {
        self.shared.lock_state().remote.clone()
    }

    /// Whether the user last connected the session to Remote Control or ended that; `None` while they did neither.
    pub fn remote_control_chosen(&self) -> Option<bool> {
        self.shared.lock_state().remote_chosen
    }

    /// Connects the session to Remote Control or ends that, when the CLI offers it.
    pub fn set_remote_control(&self, on: bool) {
        {
            let mut state = self.shared.lock_state();
            if state.remote == RemoteControl::Unavailable {
                return;
            }
            state.remote_chosen = Some(on);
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
                // The reply tells an answer that cannot be read.
                TaskOutput::read(payload.clone())
                    .map(|output| state.mapper.task_output(&task, &output))
                    .unwrap_or_default()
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
                // The reply tells an answer that cannot be read.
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
            && !state.mapper.waits_for_user()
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
    ide_agent_core::shared_extras!();

    fn is_ready(&self) -> bool {
        !self.is_ended()
    }

    fn submit(&self, message: UserMessage) -> Result<Option<String>, AgentError> {
        self.send(message).map(Some).map_err(|e| AgentError::explained(&e))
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

    fn joining(&self) -> Option<&dyn Joining> {
        Some(self)
    }

    fn prompt_signs(&self) -> Option<&dyn PromptSigns> {
        Some(self)
    }

    fn question_answers(&self) -> Option<&dyn QuestionAnswers> {
        Some(self)
    }

    fn plan_answers(&self) -> Option<&dyn PlanAnswers> {
        Some(self)
    }

    fn task_stops(&self) -> Option<&dyn TaskStops> {
        Some(self)
    }

    fn model_switch(&self) -> Option<&dyn ModelSwitch> {
        Some(self)
    }
}

/// Claude Code reads a message at the next step of the turn that runs, or begins one with it.
impl Joining for Session {
    fn join(&self, message: UserMessage) -> Result<Joined, AgentError> {
        self.submit(message).map(Joined::Taken)
    }

    fn holds(&self, _key: &str) -> bool {
        false
    }
}

ide_agent_core::prompt_signs!(Session, shared.core, {
    fn prompt_id(&self) -> Option<String> {
        Some(input::uuid())
    }
});

impl QuestionAnswers for Session {
    fn answer_questions(&self, request: &str, answers: Vec<QuestionAnswer>) -> Result<(), AgentError> {
        Session::answer_questions(self, request, answers).map_err(|e| AgentError::explained(&e))
    }
}

impl PlanAnswers for Session {
    fn answer_plan(&self, request: &str, answer: PlanAnswer) -> Result<(), AgentError> {
        Session::answer_plan(self, request, answer).map_err(|e| AgentError::explained(&e))
    }
}

impl TaskStops for Session {
    fn stop_task(&self, task: &str) -> bool {
        if self.is_ended() {
            return false;
        }
        self.shared.report(Session::stop_task(self, task));
        true
    }
}

impl ModelSwitch for Session {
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

/// Keeps a `get_context_usage` answer on the thread.
fn context_after(count: ContextCount) -> After {
    // The reply tells an answer that cannot be read.
    Box::new(move |payload, state| {
        ContextUsage::read(payload.clone())
            .map(|usage| state.mapper.context(&usage, count, SystemTime::now()))
            .unwrap_or_default()
    })
}

impl Shared {
    /// Sends `request`; its answer, the refusal, the timeout or the end of the session reaches the reply once.
    fn request<T: Answer>(self: &Arc<Self>, request: Request, after: Option<After>) -> Reply<T> {
        let id = format!("req-{}", self.next.fetch_add(1, Ordering::Relaxed));
        let (answering, reply) = ide_agent_core::reply::pair(T::read, Callback::Answering);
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
                    SessionError::Own(ClaudeError::Congested) => ControlError::Congested,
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
            if let (Err(error), Some(shared)) = (result, weak.upgrade()) {
                shared
                    .core
                    .fail_unless_ending(SessionError::Own(ClaudeError::Control(error)));
            }
        });
    }

    /// Reports the failure of `what`, which `reply` answers and nobody waits for.
    fn watch<T: Answer + 'static>(&self, what: &'static str, reply: Reply<T>) {
        reply.then(move |result| {
            if let Err(error) = result {
                report(what, &SessionError::Own(ClaudeError::Control(error)));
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
            let (Err(error), Some(shared)) = (result, weak.upgrade()) else {
                return;
            };
            if matches!(error, ControlError::Refused(_)) {
                shared.lock_state().context_refused = true;
            }
            report(
                "asking how full the context window is",
                &SessionError::Own(ClaudeError::Control(error)),
            );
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
                Ok(_) => RemoteControl::Failed(ControlError::Unexpected("no session page".into()).explain()),
                Err(error) => RemoteControl::Failed(error.explain()),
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
                state.remote = RemoteControl::Failed(error.explain());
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

    /// Writes `frame`, which nobody waits for, to do `what`.
    fn tell(&self, what: &str, frame: &Value) {
        if let Err(error) = self.write(frame) {
            report(what, &error);
        }
    }

    fn close_writer(&self) {
        self.core.set_stopping();
        self.writer.close();
    }

    fn write_line(&self, line: String) -> Result<(), SessionError> {
        let mut bytes = line.into_bytes();
        bytes.push(b'\n');
        self.writer.send(bytes).map_err(|error| match error {
            WriteError::Congested => SessionError::Own(ClaudeError::Congested),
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
            self.emit_later(Event::Failed(SessionError::SignIn(Some(why))));
        }
    }

    /// Withdraws the request `id` when it still waits for its answer, and tells its reply so.
    fn expire(&self, id: &str) {
        let pending = self.lock_pending().remove(id);
        if let Some(pending) = pending {
            self.tell("withdrawing a request without an answer", &control::cancel_frame(id));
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
                self.core.update(|state| state.mapper.withdrawn(&request_id));
            }
            other => {
                let taken = self.core.change(|state| {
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
                            self.bridge_state(state, frame, *epoch, detail.as_ref());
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
                                self.emit_later(Event::Failed(SessionError::Own(ClaudeError::RewindRejected(why))));
                            }
                        }
                        _ => {}
                    }
                    (state.mapper.map(&other, SystemTime::now()), taken)
                });
                if taken {
                    self.core.emit(Event::Changed(Vec::new()));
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
            self.core.update(|state| after(&payload, state));
        }
        pending.reply.answer(Ok(payload));
    }

    fn incoming(&self, request_id: &str, body: &Value) {
        match Incoming::read(body) {
            Incoming::CanUseTool(ask) => {
                (self.core).update(|state| state.mapper.permission(request_id, ask, SystemTime::now()));
            }
            Incoming::HookCallback { callback_id, input } => {
                let frame = match crate::hooks::hook_answer(&callback_id, &input) {
                    Some(answer) => control::success_frame(request_id, answer),
                    None => control::error_frame(request_id, &format!("unknown hook: {callback_id}")),
                };
                self.tell("answering a hook", &frame);
            }
            Incoming::UnreadableAsk { error, tool_use_id } => {
                ide_core::diag::report("claude: a permission request that does not fit its type", &error);
                self.tell(
                    "declining a permission request that cannot be read",
                    &control::success_frame(request_id, control::unreadable_ask_payload(&tool_use_id)),
                );
                self.core
                    .apply(vec![Mapper::unreadable_permission(&error, SystemTime::now())]);
            }
            // Requests the app does not serve, such as dialogs, are refused rather than allowed.
            Incoming::Other { subtype } => {
                self.tell(
                    "refusing a request the app does not serve",
                    &control::error_frame(request_id, &format!("unsupported control request: {subtype}")),
                );
            }
        }
    }
}
