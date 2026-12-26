//! Foreground work moved to the background as it starts (`Launch::background_after`), so a turn never waits for a
//! subagent or a long shell command; the CLI then reports their end as it does for work started in the background.

use std::sync::{Arc, Weak};
use std::time::Duration;

use ide_thread::{EntryKind, ToolStatus};
use serde_json::Value;

use super::Shared;
use crate::control::{Backgrounded, Request};
use crate::protocol::{Block, Message, System};

/// Whether a call of `tool` with `input` may hold the turn for long.
fn is_long(tool: &str, input: &Value) -> bool {
    tool == "Bash" && input.get("run_in_background").and_then(Value::as_bool) != Some(true)
}

impl Shared {
    /// Moves what `message` starts in the foreground to the background, now or after the launch's delay.
    pub(super) fn keep_turn_free(self: &Arc<Self>, message: &Message) {
        let Some(after) = self.background_after else {
            return;
        };
        match message {
            Message::System(System::TaskStarted(task))
                if task.is_backgrounded == Some(false)
                    && task.parent_task_id.is_none()
                    && (task.task_type.as_deref() == Some("local_agent")
                        || task.task_type.is_none() && task.subagent_type.is_some()) =>
            {
                if let Some(call) = &task.tool_use_id {
                    self.move_to_background(call.clone());
                }
            }
            Message::Assistant(assistant) if assistant.parent_tool_use_id.is_none() => {
                for block in &assistant.message.content {
                    if let Block::ToolUse { id, name, input } = block
                        && is_long(name, input)
                    {
                        self.move_after(after, id, false);
                    }
                }
            }
            _ => {}
        }
    }

    /// Has the command of the main conversation's `call`, which the user just allowed, move to the background after the
    /// launch's delay from now, as it did not run while it waited for them.
    pub(super) fn keep_turn_free_of(self: &Arc<Self>, call: &str) {
        let Some(after) = self.background_after else {
            return;
        };
        let runs = matches!(
            self.lock_state().thread.entry_by_key(call).map(|entry| &entry.kind),
            Some(EntryKind::ToolCall(tool)) if tool.parent.is_none() && is_long(&tool.name, &tool.input)
        );
        if runs {
            self.move_after(after, call, true);
        }
    }

    /// Moves `call` to the background after `after` if it still runs in the foreground then; one `allowed` meanwhile
    /// has a delay of its own.
    fn move_after(self: &Arc<Self>, after: Duration, call: &str, allowed: bool) {
        let weak: Weak<Shared> = Arc::downgrade(self);
        let call = call.to_owned();
        ide_core::timer::after(after, move || {
            if let Some(shared) = weak.upgrade()
                && shared.runs_in_foreground(&call, allowed)
            {
                shared.move_to_background(call);
            }
        });
    }

    fn runs_in_foreground(&self, call: &str, allowed: bool) -> bool {
        let state = self.lock_state();
        if !allowed && state.mapper.was_answered(call) {
            return false;
        }
        state.thread.entry_by_key(call).is_some_and(|entry| match &entry.kind {
            EntryKind::ToolCall(tool) => tool.status == ToolStatus::InProgress && tool.background_task.is_none(),
            _ => false,
        })
    }

    fn move_to_background(self: &Arc<Self>, call: String) {
        if !self.core.is_ended() {
            self.watch(
                "moving a task to the background",
                self.request::<Backgrounded>(Request::BackgroundTasks(Some(call)), None),
            );
        }
    }
}
