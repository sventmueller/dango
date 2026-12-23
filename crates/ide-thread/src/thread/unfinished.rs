//! What ends everything a thread still shows as going on, for an agent that went away without saying so itself.

use std::time::SystemTime;

use super::Thread;
use crate::model::{EntryKind, RequestState, Status, TaskStatus, ToolStatus};
use crate::update::{BackgroundPatch, SubagentPatch, ToolPatch, Update};

impl Thread {
    /// The updates that end at `at` what streams, runs or waits for an answer, and leave the thread resting.
    pub fn unfinished(&self, at: SystemTime) -> Vec<Update> {
        let mut keyed: Vec<(&str, &EntryKind)> = (self.keys.iter())
            .filter_map(|(key, id)| Some((key.as_str(), &self.entry(*id)?.kind)))
            .collect();
        keyed.sort_unstable_by_key(|(key, _)| *key);
        let mut updates: Vec<Update> = (keyed.into_iter())
            .filter_map(|(key, kind)| ended(key, kind, at))
            .collect();
        for subagent in self.subagents.iter().filter(|subagent| !subagent.status.is_final()) {
            let mut patch = SubagentPatch::new(&subagent.key, at);
            patch.status = Some(TaskStatus::Stopped);
            patch.ended = Some(at);
            patch.cancellable = Some(false);
            updates.push(Update::Subagent(patch));
        }
        let running = self.background.iter().filter(|item| !item.status.is_final());
        updates.extend(running.map(|item| {
            Update::BackgroundItem(BackgroundPatch {
                id: item.id.clone(),
                status: Some(TaskStatus::Stopped),
                ended: Some(at),
                ..BackgroundPatch::default()
            })
        }));
        updates.extend([
            Update::Background(Vec::new()),
            Update::WithdrawPreviews { lane: None },
            Update::Activity(None),
            Update::Status(Status::Idle),
        ]);
        updates
    }
}

/// The update that ends the entry with `key`, where it goes on.
fn ended(key: &str, kind: &EntryKind, at: SystemTime) -> Option<Update> {
    let streaming = match kind {
        EntryKind::AgentMessage(message) => message.streaming,
        EntryKind::Thought(thought) => thought.streaming,
        EntryKind::ToolCall(call) if matches!(call.status, ToolStatus::Pending | ToolStatus::InProgress) => {
            return Some(Update::Tool {
                key: key.to_owned(),
                patch: ToolPatch {
                    status: Some(ToolStatus::Failed),
                    ended: Some(at),
                    ..ToolPatch::default()
                },
            });
        }
        kind if kind.waits_for_answer() => {
            return Some(Update::Resolve {
                key: key.to_owned(),
                state: RequestState::Withdrawn,
            });
        }
        _ => false,
    };
    streaming.then(|| Update::Finish {
        key: key.to_owned(),
        text: None,
        at,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{AgentMessage, Lane, PermissionRequest, ThreadId, ToolCall, ToolKind};

    fn put(key: &str, entry: EntryKind) -> Update {
        Update::Put {
            lane: Lane::Main,
            key: Some(key.into()),
            at: SystemTime::UNIX_EPOCH,
            entry,
        }
    }

    fn asked() -> EntryKind {
        EntryKind::PermissionRequest(PermissionRequest {
            request_id: "r1".into(),
            tool_call: None,
            tool_name: "Bash".into(),
            title: None,
            description: None,
            reason: None,
            blocked_path: None,
            input: json!({}),
            options: Vec::new(),
            default_to_no: false,
            state: RequestState::Pending,
            answered_by: None,
        })
    }

    #[test]
    fn an_agent_that_went_away_leaves_nothing_running_streaming_or_waiting() {
        let mut thread = Thread::new(ThreadId::from("t1"), "claude", "/work");
        let mut call = ToolCall::new("c1", "Bash", ToolKind::Execute);
        call.status = ToolStatus::InProgress;
        let streaming = AgentMessage {
            markdown: "Half".into(),
            streaming: true,
        };
        thread.apply_all([
            put("m1", EntryKind::AgentMessage(streaming)),
            put("c1", EntryKind::ToolCall(call)),
            put("ask-1", asked()),
            Update::Subagent(SubagentPatch::new("helper", SystemTime::UNIX_EPOCH)),
            Update::Status(Status::RequiresAction),
        ]);
        let ended = thread.unfinished(SystemTime::UNIX_EPOCH);
        thread.apply_all(ended);

        assert!(!thread.busy());
        assert!(thread.pending_requests().is_empty());
        assert!(thread.subagents().iter().all(|subagent| subagent.status.is_final()));
        let kind = |key: &str| thread.entry_by_key(key).map(|entry| entry.kind.clone());
        assert!(matches!(kind("m1"), Some(EntryKind::AgentMessage(message)) if !message.streaming));
        assert!(matches!(kind("c1"), Some(EntryKind::ToolCall(call)) if call.status == ToolStatus::Failed));
        let before = serde_json::to_value(&thread).ok();
        let again = thread.unfinished(SystemTime::UNIX_EPOCH);
        thread.apply_all(again);
        assert_eq!(serde_json::to_value(&thread).ok(), before, "nothing is left to end");
    }
}
