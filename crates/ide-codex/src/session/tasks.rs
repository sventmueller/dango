//! Background terminals are an experimental management API, with no change notification. One worker per user
//! session polls complete, paginated snapshots. Errors keep the last known set; ending the session ends the worker.

use ide_agent_core::AgentSession;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use ide_agent_core::json::read;
use serde_json::{Value, json};

use super::transport::report;
use super::{After, Session, SessionError, Shared, reply};
use crate::mapping::Stop;
use crate::protocol::{Cursor, Page, method, text};
use crate::wire::Id;

const INTERVAL: Duration = Duration::from_secs(1);
/// How long a child's request waits for its thread to become known before it is declined.
pub(super) const EARLY_WAIT: Duration = Duration::from_secs(60);
/// The most requests waiting for their thread; past it a request is declined at once.
pub(super) const EARLY_LIMIT: usize = 256;

pub(super) struct EarlyRequest {
    pub(super) id: Id,
    method: String,
    params: Value,
    pub(super) since: Instant,
}

impl Shared {
    /// A child may ask before its parent's spawn result proves its identity. Do not reject it or answer for
    /// another client: defer supported requests until the mapper knows that this thread belongs to us, at most
    /// [`EARLY_WAIT`] or until the main turn ends.
    pub(super) fn defer_task_request(self: &Arc<Self>, id: &Id, method: &str, params: &Value) -> bool {
        if !matches!(
            method,
            method::COMMAND_APPROVAL
                | method::FILE_CHANGE_APPROVAL
                | method::PERMISSIONS_APPROVAL
                | method::USER_INPUT
                | method::ELICITATION
        ) {
            return false;
        }
        let Some(thread) = text(params, "threadId") else {
            return false;
        };
        let request = EarlyRequest {
            id: id.clone(),
            method: method.to_string(),
            params: params.clone(),
            since: Instant::now(),
        };
        {
            let mut state = self.core.state();
            if state.mapper.knows_task_thread(thread) {
                return false;
            }
            if state.early_requests.len() < EARLY_LIMIT {
                state.early_requests.push(request);
                let weak = Arc::downgrade(self);
                ide_core::timer::after(EARLY_WAIT, move || {
                    if let Some(shared) = weak.upgrade() {
                        shared.expire_early_requests(false);
                    }
                });
                return true;
            }
        }
        self.drop_early_requests(vec![request]);
        true
    }

    /// Gives up on the requests whose thread never became known: those older than [`EARLY_WAIT`], or with `all`
    /// every one, as when the main turn ended.
    pub(super) fn expire_early_requests(&self, all: bool) {
        let expired = {
            let mut state = self.core.state();
            let (expired, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut state.early_requests)
                .into_iter()
                .partition(|request| all || request.since.elapsed() >= EARLY_WAIT);
            state.early_requests = waiting;
            expired
        };
        self.drop_early_requests(expired);
    }

    /// Declines `requests` of threads never learned; on a shared server they may be another client's, so they are
    /// left to it unanswered.
    fn drop_early_requests(&self, requests: Vec<EarlyRequest>) {
        for request in requests {
            let thread = text(&request.params, "threadId").unwrap_or_default();
            let what = format!("{} of the unknown Codex thread {thread}", request.method);
            ide_core::diag::report("giving up on a request", what);
            if self.launch.shared {
                continue;
            }
            if let Some(answer) = super::aside::decline(&request.method)
                && let Err(error) = self.respond(request.id, answer)
            {
                report("declining a request of an unknown thread", &error);
            }
        }
    }

    pub(super) fn replay_task_requests(self: &Arc<Self>) {
        let ready = {
            let mut state = self.core.state();
            let (ready, waiting): (Vec<_>, Vec<_>) =
                std::mem::take(&mut state.early_requests)
                    .into_iter()
                    .partition(|request| {
                        text(&request.params, "threadId").is_some_and(|id| state.mapper.knows_task_thread(id))
                    });
            state.early_requests = waiting;
            ready
        };
        for request in ready {
            self.on_request(request.id, &request.method, &request.params);
        }
    }
}

pub(super) fn watch(shared: &Arc<Shared>) {
    let weak = Arc::downgrade(shared);
    let spawned = std::thread::Builder::new().name("codex-tasks".into()).spawn(move || {
        loop {
            let Some(shared) = weak.upgrade() else { return };
            if shared.core.is_ended() || shared.core.is_stopping() {
                return;
            }
            let threads = shared.core.state().mapper.task_threads();
            for thread in threads {
                if !terminals(&shared, &thread) {
                    return;
                }
            }
            drop(shared);
            std::thread::sleep(INTERVAL);
        }
    });
    if let Err(error) = spawned {
        shared
            .core
            .fail(SessionError::NotStarted(ide_agent_core::Cause::new(error)));
    }
}

/// Returns false only when the connection or this optional API is unavailable. A partial page or a failure never
/// clears live tasks, and each complete snapshot is applied on the reader thread in protocol order.
fn terminals(shared: &Arc<Shared>, thread: &str) -> bool {
    let mut cursor = None::<String>;
    let mut seen = BTreeSet::new();
    let mut all = Vec::new();
    loop {
        let parent = thread.to_string();
        let mut collected = all.clone();
        let after: After = Box::new(move |result, shared| {
            // The caller below tells a failure.
            if let Ok(result) = result
                && let Page {
                    data: Some(data),
                    next_cursor: None,
                } = read(result)
            {
                collected.extend(data);
                if !collected.iter().all(|terminal| {
                    ["processId", "itemId", "command"]
                        .iter()
                        .all(|field| text(terminal, field).is_some())
                }) {
                    return;
                }
                shared
                    .core
                    .update(|state| (state.mapper).background_terminals(&parent, &collected, SystemTime::now()));
            }
        });
        let answer = shared
            .call(
                method::BACKGROUND_LIST,
                json!({"threadId": thread, "cursor": cursor, "limit": 100}),
                Some(after),
                reply::raw,
            )
            .wait();
        let result = match answer {
            Ok(result) => result,
            Err(SessionError::Closed) => return false,
            Err(error) if error.is_unsupported() => return false,
            Err(error) => {
                report("listing the background terminals", &error);
                return true;
            }
        };
        let page: Page = read(&result);
        let Some(data) = page.data else {
            return true;
        };
        all.extend(data);
        cursor = page.next_cursor.as_ref().and_then(Cursor::next).map(str::to_string);
        match &cursor {
            Some(next) if seen.insert(next.clone()) => {}
            _ => return true,
        }
    }
}

impl Session {
    /// How many notifications of threads not yet known as subagents wait for their parent, for tests.
    #[doc(hidden)]
    pub fn buffered_notifications(&self) -> usize {
        self.shared.core.state().mapper.buffered()
    }

    /// Stops one subagent turn or background terminal. Returns false if the task has already ended or is unknown.
    /// The main turn is left running, and a failed request keeps the task's last known state.
    pub fn stop_task(&self, task: &str) -> bool {
        if self.is_ended() {
            return false;
        }
        let Some(stop) = self.shared.core.state().mapper.task_stop(task) else {
            return false;
        };
        match stop {
            Stop::Agent { thread, turn } => {
                let after: After = Box::new(|result, shared| {
                    if let Err(error) = result {
                        shared.core.fail(error.clone());
                    }
                });
                drop(self.shared.call(
                    method::TURN_INTERRUPT,
                    json!({"threadId": thread, "turnId": turn}),
                    Some(after),
                    reply::unit,
                ));
            }
            Stop::Process { thread, process } => {
                let task = task.to_string();
                let after: After = Box::new(move |result, shared| match result {
                    Ok(result) if result["terminated"].as_bool() == Some(true) => {
                        (shared.core).update(|state| state.mapper.process_stopped(&task, SystemTime::now()));
                    }
                    Err(error) => shared.core.fail(error.clone()),
                    _ => {}
                });
                drop(self.shared.call(
                    method::BACKGROUND_TERMINATE,
                    json!({"threadId": thread, "processId": process}),
                    Some(after),
                    reply::unit,
                ));
            }
        }
        true
    }
}
