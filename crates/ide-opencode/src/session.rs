//! A running `opencode serve --stdio`: the process the supervisor started, its address and password, the requests
//! the session sends, the event stream it reads and the thread the events fill.
//!
//! Requests and the stream run on threads of their own; the methods only start a request or take a short lock, so
//! the UI never waits for OpenCode.

mod answer;
mod children;
mod command;
mod events;
mod extras;
mod lists;
mod manage;
mod open;
mod payload;
mod reply;
mod resync;
#[cfg(test)]
mod stub;
mod switching;
mod turns;

use std::collections::{HashMap, HashSet};
use std::io::BufReader;
use std::net::{Shutdown, TcpStream};
use std::process::{ChildStdin, ChildStdout};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use ide_agent_core::asks::withdrawn;
use ide_agent_core::lines::read_lines;
use ide_agent_core::{
    AgentError, AgentSession, Answering, Asks, Core, Done, OptionAnswers, PromptSigns, Prompts, QuestionAnswers,
    Resyncing, SessionSettings,
};
use ide_core::LockIgnoringPoison;
use ide_core::lane::Serial;
use ide_process::{ProcessId, Supervisor};
use ide_thread::{ErrorKind, Status, Thread, Update, UserMessage};
use serde_json::{Value, json};

use crate::capabilities::{Capabilities, ModelRef};
use crate::http::{Endpoint, READ_TIMEOUT, encode};
use crate::launch::{Launch, Secret};
use crate::mapping::Mapper;
use crate::requests::{AskKind, Offer};

use switching::Switching;

pub use crate::error::{OpenCodeError, ServerError, SessionError};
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

type After = Box<dyn FnOnce(&Result<Value, SessionError>, &Arc<Shared>) + Send>;
/// What a request's thread hands its answer to.
type Handoff = (Option<After>, Answering<SessionError>);

struct State {
    mapper: Mapper,
    thread: Arc<Thread>,
    caps: Capabilities,
    /// OpenCode's id of the session, once it is open.
    session_id: Option<String>,
    /// The requests that wait for the user, by OpenCode's id.
    asks: Asks<Offer>,
    /// The sessions the session's subagents run in, with the name the requests they ask show.
    children: HashMap<String, String>,
    /// The key of a command's user message that waits for OpenCode's id of it, which the event stream names.
    command: Option<String>,
    prompts: Prompts,
    /// The requests whose session is being asked for, by OpenCode's id of each, with that session.
    unplaced: HashMap<String, String>,
    /// What the stream told while the server is being asked for the whole conversation again.
    reading: Option<resync::Reading>,
    /// How many such readings began.
    readings: u64,
    /// The user's messages whose turn was over by the last such reading, by OpenCode's ids, as one may come before the
    /// answer to the message's request.
    worked: HashSet<String>,
    agents: Switching<String>,
    models: Switching<ModelRef>,
}

ide_agent_core::session_state!(State);

impl State {
    /// How the thread goes on after a request left, unless another waits.
    fn goes_on(&self) -> Option<Update> {
        self.asks.resumed(self.thread.status(), self.mapper.turn.rests())
    }
}

struct Shared {
    core: Core<State, SessionError>,
    launch: Launch,
    password: Secret,
    endpoint: Mutex<Option<Endpoint>>,
    stdin: Mutex<Option<ChildStdin>>,
    stream: Mutex<Option<TcpStream>>,
    /// Sends the requests that take effect in the order they were made, from the first of them on.
    ordered: Mutex<Option<Serial>>,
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
fn address_line(line: &str) -> Option<String> {
    // What else the server prints is no JSON.
    let value: Value = serde_json::from_str(line.trim()).ok()?;
    ide_agent_core::json::read::<payload::AddressLine>(&value).url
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
            .map_err(|error| SessionError::Own(OpenCodeError::Http(error)))?;
        if !response.is_success() {
            return Err(SessionError::Own(OpenCodeError::Server(ServerError::from_response(
                &response,
            ))));
        }
        response
            .json()
            .map_err(|e| SessionError::Own(OpenCodeError::Malformed(e.to_string())))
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
        let (answering, reply) = reply::pair(read, timeout);
        let finish = |(after, answering): Handoff, result: Result<Value, SessionError>, shared: &Arc<Shared>| {
            if let Some(after) = after {
                after(&result, shared);
            }
            answering.answer(result);
        };
        let shared = self.clone();
        ide_core::thread::detach_answering(
            "opencode-call",
            (after, answering),
            move |handoff| {
                let result = shared.request_within(method, &target, body.as_ref(), timeout);
                finish(handoff, result, &shared);
            },
            |handoff, error| {
                let result = Err(SessionError::NotStarted(ide_agent_core::Cause::new(error)));
                finish(handoff, result, self);
            },
        );
        reply
    }

    /// Asks the server to stop the session's turn; a refusal is told as a failure unless the session ends meanwhile.
    fn interrupt(self: &Arc<Self>) {
        // Without a session there is no turn to stop.
        if let Ok(path) = self.session_path("/interrupt") {
            let after: After = Box::new(|result, shared| {
                if let Err(error) = result {
                    shared.core.fail_unless_ending(error.clone());
                }
            });
            drop(self.call("POST", path, None, Some(after), unit));
        }
    }

    /// Answers every open request as refused and withdraws its entry, and those the thread only shows; a compaction
    /// running outside a turn is no longer shown either.
    fn withdraw_asks(self: &Arc<Self>) {
        let asks = self.core.change(|state| {
            let asks = state.asks.take_where(|_| true);
            let mut updates = state.mapper.set_compacting(false);
            updates.extend(asks.iter().map(|(_, offer)| withdrawn(&*offer.key)));
            updates.push(Update::WithdrawPreviews { lane: None });
            updates.extend(state.goes_on());
            (updates, asks)
        });
        for (id, offer) in asks {
            let answer = match offer.kind {
                AskKind::Permission => self
                    .request_path(offer.session.as_deref(), &format!("/permission/{}/reply", encode(&id)))
                    .map(|p| ("POST", p, Some(json!({"decision": "reject"})))),
                AskKind::Form(_) => self
                    .request_path(offer.session.as_deref(), &format!("/form/{}", encode(&id)))
                    .map(|p| ("DELETE", p, None)),
            };
            // No path means that the session ended, which settles its requests.
            if offer.sending.is_none()
                && let Ok((method, path, body)) = answer
            {
                let after: After = Box::new(|result, _| {
                    if let Err(error) = result {
                        ide_core::diag::report("opencode: withdrawing a request for the user", error);
                    }
                });
                drop(self.call(method, path, body, Some(after), unit));
            }
        }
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
        let mut url = Some(url);
        read_lines(BufReader::new(stdout), STDOUT_LINE_LIMIT, "opencode", |line| {
            if url.is_some()
                && let Some(address) = address_line(line)
                && let Some(tx) = url.take()
            {
                // Nobody waits any more where the start timed out.
                drop(tx.send(address));
            }
        });
        drop(url);
        self.finish();
    }

    /// The server is gone or was stopped.
    fn finish(&self) {
        if !self.core.begin_end() {
            return;
        }
        self.close();
        self.core.update(|state| {
            let mut updates = state.asks.withdraw(|_| true);
            updates.extend(state.mapper.set_compacting(false));
            updates.push(Update::WithdrawPreviews { lane: None });
            updates
        });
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
        let password = Secret::generate().map_err(|e| SessionError::NotStarted(ide_agent_core::Cause::new(e)))?;
        let started = ide_agent_core::spawn(
            supervisor,
            &launch.program,
            launch.command(&password),
            launch.name.clone(),
        )?;
        let state = State {
            mapper: Mapper::new(ide_agent_core::mapping::new_origin()),
            thread: Arc::new(thread),
            caps: Capabilities::default(),
            session_id: None,
            asks: Asks::default(),
            children: HashMap::new(),
            command: None,
            prompts: Prompts::default(),
            unplaced: HashMap::new(),
            reading: None,
            readings: 0,
            worked: HashSet::new(),
            agents: Switching::default(),
            models: Switching::default(),
        };
        let shared = Arc::new(Shared {
            core: Core::new("opencode", supervisor, started.id, started.stderr, state, sink),
            launch,
            password,
            endpoint: Mutex::new(None),
            stdin: Mutex::new(Some(started.stdin)),
            stream: Mutex::new(None),
            ordered: Mutex::new(None),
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
            return Err(shared.core.not_started(e));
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
}

impl AgentSession for Session {
    ide_agent_core::core_calls!(shared.core);
    ide_agent_core::shared_extras!();

    fn is_ready(&self) -> bool {
        !self.is_ended() && self.shared.core.state().session_id.is_some()
    }

    fn submit(&self, message: UserMessage) -> Result<Option<String>, AgentError> {
        self.send(message).map(|()| None).map_err(|e| AgentError::explained(&e))
    }

    /// Asks OpenCode to stop the turn; open requests are refused and withdrawn.
    fn cancel(&self) {
        if self.is_ended() {
            return;
        }
        self.shared.withdraw_asks();
        let running = {
            let mut state = self.shared.core.state();
            state.mapper.turn.stop_once_begun();
            state.mapper.is_running()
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

    fn prompt_signs(&self) -> Option<&dyn PromptSigns> {
        Some(self)
    }

    fn option_answers(&self) -> Option<&dyn OptionAnswers> {
        Some(self)
    }

    fn question_answers(&self) -> Option<&dyn QuestionAnswers> {
        Some(self)
    }

    fn session_settings(&self) -> Option<&dyn SessionSettings> {
        Some(self)
    }

    fn resyncing(&self) -> Option<&dyn Resyncing> {
        Some(self)
    }
}

ide_agent_core::prompt_signs!(Session, shared.core);

impl OptionAnswers for Session {
    fn answer_option(&self, request: &str, choice: Choice) -> Result<(), AgentError> {
        self.answer(request, choice).map_err(|e| AgentError::explained(&e))
    }
}

impl QuestionAnswers for Session {
    fn answer_questions(&self, request: &str, answers: Vec<ide_thread::Answer>) -> Result<(), AgentError> {
        Session::answer_questions(self, request, answers).map_err(|e| AgentError::explained(&e))
    }
}

impl SessionSettings for Session {
    ide_agent_core::setting_calls!();

    fn settings(&self) -> ide_thread::Capabilities {
        self.capabilities().settings()
    }
}

impl Resyncing for Session {
    fn resync(&self, done: Done) {
        Session::resync(self).then(move |result| done(result.map_err(|e| AgentError::explained(&e))));
    }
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
}
