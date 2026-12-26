//! Foreground work moved to the background as it starts (`Launch::background_after`), so a turn never waits for a
//! subagent or a long shell command; the CLI then reports their end as it does for work started in the background.

use std::sync::{Arc, Weak};

use ide_thread::{EntryKind, ToolStatus};

use super::Shared;
use crate::control::{Backgrounded, Request};
use crate::protocol::{Block, Message, System};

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
                        && name == "Bash"
                        && input.get("run_in_background").and_then(serde_json::Value::as_bool) != Some(true)
                    {
                        let weak: Weak<Shared> = Arc::downgrade(self);
                        let call = id.clone();
                        ide_core::timer::after(after, move || {
                            if let Some(shared) = weak.upgrade()
                                && shared.runs_in_foreground(&call)
                            {
                                shared.move_to_background(call);
                            }
                        });
                    }
                }
            }
            _ => {}
        }
    }

    fn runs_in_foreground(&self, call: &str) -> bool {
        let state = self.lock_state();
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
