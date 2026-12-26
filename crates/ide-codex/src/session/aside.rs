//! Side questions (`/btw`): each is answered in an ephemeral thread beside the session's own, one at a time. The
//! side thread forks the last completed turn, or starts empty before there is one, as Codex cannot fork a thread
//! without one; it never asks for approval and only reads. Its notifications and requests are taken here before
//! anything else sees them, so they never reach the thread model, the subagent buffer or the deferred requests.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use ide_agent_core::Answering;
use ide_agent_core::json::{lenient, object, read};
use serde::Deserialize;
use serde_json::{Value, json};

use super::transport::report;
use super::{After, Answer, Reply, Session, SessionError, Shared, reply};
use crate::CodexError;
use crate::protocol::{ItemHead, ThreadOpened, ThreadRef, TurnAnswer, TurnHead, method, text};
use crate::wire::{Id, Message, RpcError};

/// How long one side question may take.
const ASIDE_TIMEOUT: Duration = Duration::from_secs(300);

/// How many ended side threads stay known, so their late notifications are dropped.
const RETIRED: usize = 16;

/// What a report calls letting go of a side question's thread, and stopping its turn.
const LEAVING: &str = "leaving a side question's thread";
const STOPPING: &str = "stopping a side question";

struct Question {
    id: i64,
    text: String,
    answering: Answering<SessionError>,
}

struct Side {
    question: Question,
    thread: Option<String>,
    turn: Option<String>,
    /// The message that streams now.
    streamed: String,
    /// The messages before it.
    completed: Vec<String>,
}

impl Side {
    /// The message that streamed is over, with `text` where the server repeats it whole.
    fn message_completed(&mut self, text: Option<String>) {
        let streamed = std::mem::take(&mut self.streamed);
        self.completed
            .push(text.filter(|text| !text.is_empty()).unwrap_or(streamed));
    }

    fn answer(&self) -> String {
        let messages = self.completed.iter().chain([&self.streamed]);
        let said: Vec<&str> = messages.map(String::as_str).filter(|text| !text.is_empty()).collect();
        said.join("\n\n")
    }
}

/// The side questions of a session: the one being answered, those waiting, and the side threads that ended.
#[derive(Default)]
pub(super) struct Asides {
    active: Option<Side>,
    queue: VecDeque<Question>,
    retired: VecDeque<String>,
    /// The session thread's last completed turn, which a fork ends with.
    last_turn: Option<String>,
}

impl Asides {
    /// Whether `thread` is a side thread, running or ended.
    pub(super) fn owns(&self, thread: &str) -> bool {
        self.active.as_ref().and_then(|s| s.thread.as_deref()) == Some(thread)
            || self.retired.iter().any(|t| t == thread)
    }

    /// Learns the last completed turn of a resumed thread's history.
    pub(super) fn learn_history(&mut self, turns: &[TurnHead]) {
        if let Some(turn) = (turns.iter())
            .filter(|t| t.status.as_deref() == Some("completed"))
            .filter_map(|t| t.id.as_deref())
            .next_back()
        {
            self.last_turn = Some(turn.to_string());
        }
    }

    fn retire(&mut self, thread: String) {
        if self.retired.len() >= RETIRED {
            self.retired.pop_front();
        }
        self.retired.push_back(thread);
    }
}

fn answer(value: Value) -> Result<String, SessionError> {
    match value {
        Value::String(text) => Ok(text),
        other => Err(SessionError::Own(CodexError::Malformed(format!(
            "a side answer of {other}"
        )))),
    }
}

/// The thread a notification or request names.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ThreadOf {
    #[serde(default, deserialize_with = "lenient")]
    thread_id: Option<String>,
    #[serde(default, deserialize_with = "object")]
    thread: ThreadRef,
}

/// What the notifications of a side thread carry that is read.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SideNotification {
    #[serde(default, deserialize_with = "object")]
    turn: TurnHead,
    #[serde(default, deserialize_with = "lenient")]
    delta: Option<String>,
    #[serde(default, deserialize_with = "object")]
    item: ItemHead,
    #[serde(default, deserialize_with = "lenient")]
    will_retry: bool,
    /// Kept as it came for the error that reports it; `null` when it is missing.
    #[serde(default)]
    error: Value,
}

fn thread_of(params: &Value) -> Option<String> {
    let of: ThreadOf = read(params);
    of.thread_id.or(of.thread.id)
}

fn failure(error: &Value) -> SessionError {
    let message = text(error, "message").unwrap_or("the side question failed");
    let mut failure = RpcError::new(-32603, message);
    failure.data = Some(error.clone());
    SessionError::Own(CodexError::Server(failure))
}

/// The answer that refuses the server's request `method`, `None` when it has no refusal of its own.
pub(super) fn decline(method: &str) -> Option<Value> {
    Some(match method {
        method::COMMAND_APPROVAL | method::FILE_CHANGE_APPROVAL => json!({"decision": "decline"}),
        method::PERMISSIONS_APPROVAL => json!({"permissions": {}, "scope": "turn"}),
        method::USER_INPUT => json!({"answers": {}}),
        method::ELICITATION => json!({"action": "decline", "content": null}),
        _ => return None,
    })
}

impl Shared {
    /// Takes a notification of a side thread; also learns when the session's own turn completes.
    pub(super) fn aside_notification(self: &Arc<Self>, method: &str, params: &Value) -> bool {
        let Some(thread) = thread_of(params) else {
            return false;
        };
        let ending = {
            let mut state = self.core.state();
            if method == "turn/completed" && state.thread_id.as_deref() == Some(thread.as_str()) {
                let turn = read::<SideNotification>(params).turn;
                if turn.status.as_deref() == Some("completed") {
                    state.asides.last_turn = turn.id;
                }
                return false;
            }
            if !state.asides.owns(&thread) {
                return false;
            }
            let Some(side) = state
                .asides
                .active
                .as_mut()
                .filter(|s| s.thread.as_deref() == Some(thread.as_str()))
            else {
                return true;
            };
            let params: SideNotification = read(params);
            let result = match method {
                "turn/started" => {
                    side.turn = params.turn.id;
                    None
                }
                "item/agentMessage/delta" => {
                    side.streamed.push_str(params.delta.as_deref().unwrap_or_default());
                    None
                }
                "item/completed" => {
                    if params.item.kind.as_deref() == Some("agentMessage") {
                        side.message_completed(params.item.text);
                    }
                    None
                }
                "turn/completed" => {
                    if params.turn.status.as_deref() == Some("failed") {
                        Some(Err(failure(&params.turn.error)))
                    } else {
                        Some(Ok(side.answer()))
                    }
                }
                "error" if !params.will_retry => Some(Err(failure(&params.error))),
                _ => None,
            };
            result.map(|r| (side.question.id, r))
        };
        if let Some((id, result)) = ending {
            self.end_aside(id, result);
        }
        true
    }

    /// Refuses a request of a side thread at once: it runs without approvals, and nobody would see it.
    pub(super) fn decline_aside_request(&self, id: &Id, method: &str, params: &Value) -> bool {
        let Some(thread) = text(params, "threadId") else {
            return false;
        };
        if !self.core.state().asides.owns(thread) {
            return false;
        }
        let message = match decline(method) {
            Some(result) => Message::Response { id: id.clone(), result },
            None => Message::Error {
                id: Some(id.clone()),
                error: RpcError::new(RpcError::METHOD_NOT_FOUND, format!("{method} is not supported")),
            },
        };
        if let Err(error) = self.write(&message) {
            report("declining a request of a side question", &error);
        }
        true
    }

    /// Starts the next waiting question unless one is being answered.
    fn begin_aside(self: &Arc<Self>) {
        let (id, request, params) = {
            let mut state = self.core.state();
            if state.asides.active.is_some() {
                return;
            }
            let Some(question) = state.asides.queue.pop_front() else {
                return;
            };
            let Some(ours) = state.thread_id.clone() else {
                drop(state);
                question.answering.answer(Err(SessionError::Closed));
                return;
            };
            let (request, params) = match &state.asides.last_turn {
                Some(turn) => (
                    method::THREAD_FORK,
                    json!({"threadId": ours, "ephemeral": true, "excludeTurns": true, "lastTurnId": turn,
                           "approvalPolicy": "never", "sandbox": "read-only"}),
                ),
                None => (
                    method::THREAD_START,
                    json!({"cwd": self.launch.folder().to_string_lossy(), "ephemeral": true,
                           "approvalPolicy": "never", "sandbox": "read-only"}),
                ),
            };
            let id = question.id;
            state.asides.active = Some(Side {
                question,
                thread: None,
                turn: None,
                streamed: String::new(),
                completed: Vec::new(),
            });
            (id, request, params)
        };
        let after: After = Box::new(move |result, shared| shared.side_opened(id, result));
        drop(self.call(request, params, Some(after), reply::unit));
    }

    /// The side thread of question `id` is open: its id is known before its turn starts, so none of its
    /// notifications pass unrecognised.
    fn side_opened(self: &Arc<Self>, id: i64, result: &Answer) {
        let thread = match result {
            Ok(value) => read::<ThreadOpened>(value).thread.id,
            Err(error) => return self.end_aside(id, Err(error.clone())),
        };
        let Some(thread) = thread else {
            return self.end_aside(
                id,
                Err(SessionError::Own(CodexError::Malformed(
                    "the side thread has no id".into(),
                ))),
            );
        };
        let question = {
            let mut state = self.core.state();
            match state.asides.active.as_mut() {
                Some(side) if side.question.id == id => {
                    side.thread = Some(thread.clone());
                    Some(side.question.text.clone())
                }
                _ => {
                    state.asides.retire(thread.clone());
                    None
                }
            }
        };
        let Some(question) = question else {
            let params = json!({"threadId": thread});
            self.call_unwatched(LEAVING, method::THREAD_UNSUBSCRIBE, params);
            return;
        };
        let input = json!([{"type": "text", "text": question, "text_elements": []}]);
        let params = json!({"threadId": thread, "input": input});
        let after: After = Box::new(move |result, shared| shared.side_turn(id, &thread, result));
        drop(self.call(method::TURN_START, params, Some(after), reply::unit));
    }

    fn side_turn(self: &Arc<Self>, id: i64, thread: &str, result: &Answer) {
        let value = match result {
            Ok(value) => value,
            Err(error) => return self.end_aside(id, Err(error.clone())),
        };
        let Some(turn) = read::<TurnAnswer>(value).turn.id else {
            return;
        };
        let current = match self.core.state().asides.active.as_mut() {
            Some(side) if side.question.id == id => {
                side.turn.get_or_insert_with(|| turn.clone());
                true
            }
            _ => false,
        };
        if !current {
            let params = json!({"threadId": thread, "turnId": turn});
            self.call_unwatched(STOPPING, method::TURN_INTERRUPT, params);
        }
    }

    /// Ends question `id` with `result`, leaves its side thread and starts the next question.
    fn end_aside(self: &Arc<Self>, id: i64, result: Result<String, SessionError>) {
        let side = {
            let mut state = self.core.state();
            if state.asides.active.as_ref().is_none_or(|s| s.question.id != id) {
                return;
            }
            let side = state.asides.active.take();
            if let Some(thread) = side.as_ref().and_then(|s| s.thread.clone()) {
                state.asides.retire(thread);
            }
            side
        };
        let Some(side) = side else { return };
        if let Some(thread) = &side.thread {
            let params = json!({"threadId": thread});
            self.call_unwatched(LEAVING, method::THREAD_UNSUBSCRIBE, params);
        }
        side.question.answering.answer(result.map(Value::String));
        self.begin_aside();
    }

    /// Gives up question `id`, waiting or being answered; a running side turn is interrupted.
    pub(super) fn abandon_aside(self: &Arc<Self>, id: i64, error: SessionError) {
        let interrupt = {
            let mut state = self.core.state();
            if let Some(at) = state.asides.queue.iter().position(|q| q.id == id) {
                let question = state.asides.queue.remove(at);
                drop(state);
                if let Some(question) = question {
                    question.answering.answer(Err(error));
                }
                return;
            }
            match &state.asides.active {
                Some(side) if side.question.id == id => side.thread.clone().zip(side.turn.clone()),
                _ => return,
            }
        };
        if let Some((thread, turn)) = interrupt {
            let params = json!({"threadId": thread, "turnId": turn});
            self.call_unwatched(STOPPING, method::TURN_INTERRUPT, params);
        }
        self.end_aside(id, Err(error));
    }
}

impl Session {
    /// Asks `question` beside the thread, in an ephemeral copy that knows its completed turns, may only read and
    /// asks for nothing; the thread itself stays as it is. A question asked while another is answered waits for it.
    pub fn ask_aside(&self, question: &str) -> Reply<String> {
        let ahead = {
            let state = self.shared.core.state();
            u32::try_from(state.asides.queue.len()).unwrap_or(u32::MAX) + u32::from(state.asides.active.is_some())
        };
        let timeout = ASIDE_TIMEOUT.saturating_mul(ahead.saturating_add(1));
        let (answering, reply) = reply::pair(answer);
        if self.thread_id().is_err() {
            answering.answer(Err(SessionError::Closed));
            return reply;
        }
        let id = self.shared.next_id();
        self.shared.core.state().asides.queue.push_back(Question {
            id,
            text: question.to_string(),
            answering,
        });
        let shared = Arc::downgrade(&self.shared);
        ide_core::timer::after(timeout, move || {
            if let Some(shared) = shared.upgrade() {
                shared.abandon_aside(id, SessionError::Timeout);
            }
        });
        self.shared.begin_aside();
        reply
    }

    /// Stops every side question, the one being answered and those waiting; their replies say the session closed
    /// them.
    pub fn cancel_aside(&self) {
        let ids: Vec<i64> = {
            let state = self.shared.core.state();
            let asides = &state.asides;
            asides
                .active
                .iter()
                .map(|s| s.question.id)
                .chain(asides.queue.iter().map(|q| q.id))
                .collect()
        };
        for id in ids {
            self.shared.abandon_aside(id, SessionError::Closed);
        }
    }

    /// Whether a side question is being answered or waits.
    pub fn is_asking_aside(&self) -> bool {
        let state = self.shared.core.state();
        state.asides.active.is_some() || !state.asides.queue.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notification_names_its_thread_by_id_or_in_its_thread() {
        assert_eq!(
            thread_of(&json!({"threadId": "a", "thread": {"id": "b"}})).as_deref(),
            Some("a")
        );
        assert_eq!(
            thread_of(&json!({"threadId": 1, "thread": {"id": "b"}})).as_deref(),
            Some("b")
        );
        assert_eq!(thread_of(&json!({"thread": "b"})), None);
        assert_eq!(thread_of(&json!(null)), None);
    }

    #[test]
    fn a_side_notification_reads_whole_or_in_part() {
        let full: SideNotification = read(
            &json!({"turn": {"id": "t", "status": "failed", "error": {"message": "m"}},
            "delta": "d", "item": {"type": "agentMessage", "text": "x"}, "willRetry": true, "error": "e"}),
        );
        assert_eq!(
            (full.turn.id.as_deref(), full.turn.status.as_deref()),
            (Some("t"), Some("failed"))
        );
        assert_eq!(full.turn.error, json!({"message": "m"}));
        assert_eq!(full.delta.as_deref(), Some("d"));
        assert_eq!(
            (full.item.kind.as_deref(), full.item.text.as_deref()),
            (Some("agentMessage"), Some("x"))
        );
        assert!(full.will_retry);
        assert_eq!(full.error, json!("e"));
        let odd: SideNotification = read(&json!({"turn": "t", "item": null, "willRetry": "yes", "delta": 2}));
        assert!(odd.turn.id.is_none() && odd.turn.error.is_null() && odd.item.kind.is_none());
        assert!(!odd.will_retry && odd.delta.is_none() && odd.error.is_null());
    }

    #[test]
    fn an_answer_of_several_messages_keeps_them_apart() {
        let (answering, _reply) = reply::pair(answer);
        let mut side = Side {
            question: Question {
                id: 1,
                text: "What is it?".into(),
                answering,
            },
            thread: None,
            turn: None,
            streamed: "I look.".into(),
            completed: Vec::new(),
        };
        assert_eq!(side.answer(), "I look.");
        side.message_completed(Some("I look.".into()));
        side.streamed.push_str("# It is x.");
        assert_eq!(side.answer(), "I look.\n\n# It is x.");
        side.message_completed(None);
        assert_eq!(side.answer(), "I look.\n\n# It is x.");
    }

    #[test]
    fn the_last_completed_turn_of_a_history_is_learned() {
        let thread: ThreadRef = read(&json!({"turns": [{"id": "a", "status": "completed"},
            {"id": "b", "status": "completed"}, {"id": "c", "status": "failed"}, {"status": "completed"}, "d"]}));
        let mut asides = Asides::default();
        asides.learn_history(&thread.turns);
        assert_eq!(asides.last_turn.as_deref(), Some("b"));
        asides.learn_history(&[]);
        assert_eq!(
            asides.last_turn.as_deref(),
            Some("b"),
            "nothing completed changes nothing"
        );
    }
}
