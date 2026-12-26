//! The tool calls a turn leaves open when it ends: the protocol asks the client to mark those of a cancelled turn
//! itself, so the agent need not report them.

use std::time::SystemTime;

use ide_agent_core::mapping::close_tool;
use ide_thread::{ToolStatus, Update};

use super::Mapper;

impl Mapper {
    /// Ends as failed the calls the agent left open; a later turn no longer counts them as its own.
    pub(super) fn close_calls(&mut self, at: SystemTime) -> Vec<Update> {
        self.tools
            .iter_mut()
            .filter_map(|(id, tool)| {
                std::mem::take(&mut tool.open).then(|| close_tool(id.clone(), ToolStatus::Failed, at))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use ide_thread::{EntryKind, ErrorKind, Thread, ThreadId, UserMessage};
    use serde_json::json;

    use super::*;
    use crate::capabilities::Capabilities;

    const NOW: SystemTime = SystemTime::UNIX_EPOCH;

    /// The status of the calls `done` and `open` after a turn that `end` ends, of which the agent only ended `done`.
    fn after(end: impl FnOnce(&mut Mapper) -> Vec<Update>) -> [ToolStatus; 2] {
        let (mut mapper, mut caps) = (Mapper::new(), Capabilities::default());
        let mut thread = Thread::new(ThreadId::new(), "acp", "/w");
        let (_, begun) = mapper.begin_turn(&UserMessage::default(), NOW).unwrap();
        thread.apply_all(begun);
        let updates = [
            json!({"sessionUpdate": "tool_call", "toolCallId": "done", "title": "ls", "status": "in_progress"}),
            json!({"sessionUpdate": "tool_call", "toolCallId": "open", "title": "ls", "status": "pending"}),
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "done", "status": "completed"}),
        ];
        for update in updates {
            let told = json!({"sessionId": "s", "update": update});
            thread.apply_all(mapper.apply_json(&told, &mut caps, NOW).0);
        }
        thread.apply_all(end(&mut mapper));
        ["done", "open"].map(|id| match thread.entry_by_key(id).map(|entry| &entry.kind) {
            Some(EntryKind::ToolCall(call)) => call.status.clone(),
            other => panic!("{other:?}"),
        })
    }

    #[test]
    fn a_turn_that_is_cancelled_or_fails_ends_the_calls_the_agent_left_open() {
        let closed = [ToolStatus::Completed, ToolStatus::Failed];
        let answered = |reason: &str| {
            let answer = json!({"stopReason": reason});
            after(move |mapper| mapper.prompt_answered_json(&answer, NOW))
        };
        assert_eq!(answered("cancelled"), closed);
        assert_eq!(answered("max_tokens"), closed);
        assert_eq!(
            after(|mapper| mapper.turn_failed(ErrorKind::Api, "no".into(), NOW)),
            closed
        );
        assert_eq!(answered("end_turn"), [ToolStatus::Completed, ToolStatus::Pending]);
    }
}
