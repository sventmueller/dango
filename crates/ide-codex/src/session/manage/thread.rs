//! The calls of a session that act on its thread: reviews, compaction, the goal, the name, archiving and deleting,
//! and memories.

use serde_json::{Value, json};

use crate::CodexError;
use crate::manage::{self, Goal, GoalUpdate, ReviewStarted, ReviewTarget};
use crate::protocol::{method, text};
use crate::session::{After, Event, Reply, Session, SessionError, Shared, reply};

/// Keeps the goal an answer reports and tells the UI.
fn learn_goal() -> After {
    Box::new(|result, shared| {
        // The reply tells the caller of a failure.
        if let Ok(result) = result
            && let Ok(goal) = manage::goal(result.clone())
        {
            shared.core.state().goal = goal;
            shared.core.emit(Event::Goal);
        }
    })
}

fn cleared(result: Value) -> Result<bool, SessionError> {
    Ok(ide_agent_core::json::read::<crate::protocol::GoalCleared>(&result).cleared)
}

fn set_goal(result: Value) -> Result<Goal, SessionError> {
    manage::goal(result)?.ok_or_else(|| SessionError::Own(CodexError::Malformed("thread/goal/set has no goal".into())))
}

impl Shared {
    /// `thread/goal/updated` or `thread/goal/cleared` for this session's thread.
    pub(in crate::session) fn goal_changed(&self, params: &Value) {
        if text(params, "threadId") != self.core.state().thread_id.as_deref() {
            return;
        }
        match manage::goal(params.clone()) {
            Ok(goal) => self.core.state().goal = goal,
            Err(error) => return ide_core::diag::report("codex: reading the goal that changed", error),
        }
        self.core.emit(Event::Goal);
    }
}

impl Session {
    fn on_thread(&self, method: &str, extra: Value) -> Result<Reply<()>, SessionError> {
        let mut params = json!({"threadId": self.thread_id()?});
        if let (Some(params), Value::Object(extra)) = (params.as_object_mut(), extra) {
            params.extend(extra);
        }
        Ok(self.shared.call(method, params, None, reply::unit))
    }

    /// Starts a review of `target` as a turn of this thread.
    pub fn review(&self, target: &ReviewTarget) -> Result<Reply<ReviewStarted>, SessionError> {
        let params = json!({"threadId": self.thread_id()?, "target": target.json()});
        Ok(self
            .shared
            .call(method::REVIEW_START, params, None, manage::review_started))
    }

    /// Compacts the thread's context; the compaction shows as an item of the thread.
    pub fn compact(&self) -> Result<Reply<()>, SessionError> {
        self.on_thread(method::THREAD_COMPACT_START, Value::Null)
    }

    /// The thread's goal as Codex last reported it; `Event::Goal` says when it changes.
    pub fn goal(&self) -> Option<Goal> {
        self.shared.core.state().goal.clone()
    }

    pub fn goal_get(&self) -> Result<Reply<Option<Goal>>, SessionError> {
        let params = json!({"threadId": self.thread_id()?});
        Ok(self
            .shared
            .call(method::THREAD_GOAL_GET, params, Some(learn_goal()), manage::goal))
    }

    /// Sets or changes the thread's goal as the user.
    pub fn goal_set(&self, update: &GoalUpdate) -> Result<Reply<Goal>, SessionError> {
        let params = update.params(&self.thread_id()?);
        Ok(self
            .shared
            .call(method::THREAD_GOAL_SET, params, Some(learn_goal()), set_goal))
    }

    /// Removes the thread's goal as the user; the answer is whether there was one.
    pub fn goal_clear(&self) -> Result<Reply<bool>, SessionError> {
        let params = json!({"threadId": self.thread_id()?, "origin": "user"});
        let after: After = Box::new(|result, shared| {
            if result.is_ok() {
                shared.core.state().goal = None;
                shared.core.emit(Event::Goal);
            }
        });
        Ok(self
            .shared
            .call(method::THREAD_GOAL_CLEAR, params, Some(after), cleared))
    }

    pub fn set_name(&self, name: &str) -> Result<Reply<()>, SessionError> {
        self.on_thread(method::THREAD_NAME_SET, json!({"name": name}))
    }

    pub fn archive(&self) -> Result<Reply<()>, SessionError> {
        self.on_thread(method::THREAD_ARCHIVE, Value::Null)
    }

    pub fn delete(&self) -> Result<Reply<()>, SessionError> {
        self.on_thread(method::THREAD_DELETE, Value::Null)
    }

    /// Turns memories on or off for this thread (experimental).
    pub fn set_memory_mode(&self, enabled: bool) -> Result<Reply<()>, SessionError> {
        let mode = if enabled { "enabled" } else { "disabled" };
        self.on_thread(method::THREAD_MEMORY_MODE_SET, json!({"mode": mode}))
    }
}
