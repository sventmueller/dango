//! The calls every session takes, which the driver makes without asking which path it drives. What a path cannot
//! do is said as an error in plain words, never guessed at.

use std::any::Any;
use std::sync::Arc;
use std::time::Duration;

use ide_thread::{Answer, Capabilities, PermissionRequest, Thread, UserMessage};
use serde_json::Value;

use crate::answer::{Choice, PermissionAnswer, PlanAnswer};

/// Why a prompt did not go out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendFailure {
    /// The session still starts the turn before, whose end already showed; the prompt goes out a moment later.
    Busy,
    /// The path refused it, in its own words.
    Failed(String),
}

/// What a path says it cannot do.
pub fn unsupported(what: &str) -> String {
    format!("this agent takes no {what}")
}

/// A running session on one of the paths: send, stop, answer, read the thread. Clones of a session share it; the
/// calls only queue work or take a short lock, so the main thread never waits for the agent.
pub trait AgentSession: Any {
    /// The thread as it is now, shared with the session, which copies it before its next change.
    fn thread(&self) -> Arc<Thread>;

    /// Whether the session is open and takes prompts.
    fn is_ready(&self) -> bool;

    /// Whether the agent's process has ended.
    fn is_ended(&self) -> bool;

    /// Whether a turn runs that the thread's status does not show yet, as on a path that sets the status from its
    /// turn's own copy of the thread.
    fn busy(&self) -> bool {
        false
    }

    /// Sends `message`: it starts a turn, or goes into the one that runs where the path can; the agent's id for the
    /// message, where the path gives one.
    fn submit(&self, message: UserMessage) -> Result<Option<String>, SendFailure>;

    /// Whether a prompt can carry a schema for its answer (C63).
    fn takes_schema(&self) -> bool {
        false
    }

    /// Starts a turn with `message` whose final answer follows the JSON schema `schema`.
    fn submit_with_schema(&self, _message: UserMessage, _schema: Value) -> Result<(), SendFailure> {
        Err(SendFailure::Failed(unsupported("schema for its answer")))
    }

    /// Stops the running turn; background work goes on.
    fn cancel(&self);

    /// Ends the session and its process, which gets `grace` to end on its own before the supervisor's signals.
    fn stop(&self, grace: Duration);

    /// Answers the permission request `request`; a path that only takes one of the request's options takes
    /// allowing once or refusing.
    fn answer_permission(&self, request: &PermissionRequest, answer: PermissionAnswer) -> Result<(), String> {
        let choice = answer.choice(request)?;
        self.answer_option(&request.request_id, choice)
    }

    /// Answers the request `request` with one of its options, or dismisses it.
    fn answer_option(&self, _request: &str, _choice: Choice) -> Result<(), String> {
        Err(unsupported("answer by the request's options"))
    }

    /// Answers the questions of `request`.
    fn answer_questions(&self, _request: &str, _answers: Vec<Answer>) -> Result<(), String> {
        Err(unsupported("answers to questions"))
    }

    /// Answers the plan `request`.
    fn answer_plan(&self, _request: &str, _answer: PlanAnswer) -> Result<(), String> {
        Err(unsupported("plans"))
    }

    /// Stops the background task or subagent `task`; false where the path cannot.
    fn stop_task(&self, _task: &str) -> bool {
        false
    }

    /// Switches the model of the running session, where the path can do that without starting again.
    fn set_model(&self, _model: &str) -> Result<(), String> {
        Err(unsupported("switch of the model"))
    }

    /// The modes and settings the session lets the user choose, as an ACP agent's; `None` where the path has its
    /// own, as Claude has.
    fn settings(&self) -> Option<Capabilities> {
        None
    }

    /// Switches the session to the mode `mode` of its settings.
    fn set_mode(&self, _mode: &str) -> Result<(), String> {
        Err(unsupported("modes"))
    }

    /// Sets the setting `option` of its settings to `value`.
    fn set_option(&self, _option: &str, _value: &str) -> Result<(), String> {
        Err(unsupported("settings"))
    }

    /// Reads messages, waiting requests and usage from the agent again and hands the outcome to `done` on another
    /// thread; false where the path's stream cannot break off.
    fn resync(&self, _done: Box<dyn FnOnce(Result<(), String>) + Send>) -> bool {
        false
    }
}
