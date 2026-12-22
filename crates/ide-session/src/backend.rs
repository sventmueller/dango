//! The session behind a driver: one of the four paths behind `AgentSession`, or in the self-test the scripted session
//! or a played recording of Claude. What only one path offers is reached by its session's type.

use std::any::Any;
use std::sync::Arc;
use std::time::Duration;

use ide_agent_core::{AgentError, AgentSession, Joined, PermissionAnswer};
use ide_thread::{PermissionRequest, Thread, UserMessage};

/// What the model reads when a refusal carries no reason of its own; for the model, so not translated.
pub(crate) const DENIED: &str = "The user denied this tool call.";

/// How long a stopped process gets to end on its own before the supervisor's signals.
pub(crate) const GRACE: Duration = Duration::from_secs(2);

pub(crate) struct Backend(Box<dyn AgentSession>);

impl Backend {
    pub(crate) fn new(session: impl AgentSession) -> Backend {
        Backend(Box::new(session))
    }

    /// The session as its path's own type `S`; `None` on the other paths.
    pub(crate) fn get<S: AgentSession>(&self) -> Option<&S> {
        let session: &dyn Any = self.0.as_ref();
        session.downcast_ref()
    }

    pub(crate) fn snapshot(&self) -> Arc<Thread> {
        self.0.thread()
    }

    /// Whether the agent works on a turn as its session stands now, not as of the last flush.
    pub(crate) fn works(&self) -> bool {
        self.busy() || self.snapshot().busy()
    }

    /// Sends `message`, with `schema` for its answer where one is given.
    pub(crate) fn send(
        &self,
        message: UserMessage,
        schema: Option<serde_json::Value>,
    ) -> Result<Option<String>, AgentError> {
        match schema {
            Some(schema) => self.0.submit_with_schema(message, schema).map(|()| None),
            None => self.0.submit(message),
        }
    }

    /// Sends `message` into the turn that runs.
    pub(crate) fn join(&self, message: UserMessage) -> Result<Joined, AgentError> {
        self.0.join(message)
    }

    /// Allows `request` once, or refuses it with `reason` where the path tells the agent one.
    pub(crate) fn permission(
        &self,
        request: &PermissionRequest,
        allow: bool,
        reason: Option<&str>,
    ) -> Result<(), AgentError> {
        let answer = if allow {
            PermissionAnswer::allow()
        } else {
            PermissionAnswer::Deny {
                message: reason.unwrap_or(DENIED).to_string(),
                interrupt: false,
            }
        };
        self.0.answer_permission(request, answer)
    }

    /// Whether a recording plays instead of an agent.
    pub(crate) fn is_replay(&self) -> bool {
        #[cfg(any(test, feature = "selftest"))]
        {
            self.get::<Replaying>().is_some()
        }
        #[cfg(not(any(test, feature = "selftest")))]
        {
            false
        }
    }
}

impl std::ops::Deref for Backend {
    type Target = dyn AgentSession;

    fn deref(&self) -> &Self::Target {
        self.0.as_ref()
    }
}

/// A recording of Claude that plays instead of an agent; it takes no prompts.
#[cfg(any(test, feature = "selftest"))]
pub(crate) struct Replaying(pub(crate) std::cell::RefCell<ide_claude::replay::Replay>);

#[cfg(any(test, feature = "selftest"))]
impl AgentSession for Replaying {
    fn thread(&self) -> Arc<Thread> {
        Arc::new(self.0.borrow().thread().clone())
    }

    fn is_ready(&self) -> bool {
        false
    }

    fn is_ended(&self) -> bool {
        false
    }

    fn submit(&self, _message: UserMessage) -> Result<Option<String>, AgentError> {
        Err(AgentError::unsupported("prompts"))
    }

    fn cancel(&self) {}

    fn stop(&self, _grace: Duration) {}

    fn answer_permission(&self, _request: &PermissionRequest, _answer: PermissionAnswer) -> Result<(), AgentError> {
        Err(AgentError::unsupported("answers"))
    }

    fn question_answers(&self) -> Option<&dyn ide_agent_core::QuestionAnswers> {
        Some(self)
    }
}

#[cfg(any(test, feature = "selftest"))]
impl ide_agent_core::QuestionAnswers for Replaying {
    fn answer_questions(&self, _request: &str, _answers: Vec<ide_thread::Answer>) -> Result<(), AgentError> {
        Err(AgentError::unsupported("answers"))
    }
}

#[cfg(any(test, feature = "selftest"))]
impl Backend {
    /// Plays recorded `lines` into a recording's thread; what changed, `None` on the other paths.
    pub(crate) fn feed(&self, lines: &str) -> Option<Vec<ide_thread::Change>> {
        Some(self.get::<Replaying>()?.0.borrow_mut().feed_all(lines))
    }

    /// Answers the plan `request` of a recording with the frame a session would send; what changed, `None` on the
    /// other paths.
    pub(crate) fn replay_plan(
        &self,
        request: &str,
        answer: ide_agent_core::PlanAnswer,
    ) -> Option<Vec<ide_thread::Change>> {
        Some(self.get::<Replaying>()?.0.borrow_mut().answer_plan(request, &answer))
    }
}
