//! How a session ends: when its connection closes, as the agent exited or was stopped, and after a panic on the
//! thread that runs the connection, which is told as that end is, so the tab does not stay running.

use std::time::SystemTime;

use ide_agent_core::Turn;
use ide_core::LockIgnoringPoison;
use ide_thread::{ErrorKind, Status, Update};

use super::Shared;

impl Shared {
    /// The connection ended: the process is gone or was stopped.
    pub(super) fn finish(&self, result: Result<(), agent_client_protocol::Error>) {
        if !self.core.begin_end() {
            return;
        }
        *self.connection.lock_ignoring_poison() = None;
        self.core.tell_end(|state, ending| {
            let running = state.thread.status() != Status::Idle;
            let now = SystemTime::now();
            let mut updates = state.withdraw_asks();
            if ending.asked && running {
                state.mapper.turn = Turn::Idle;
                updates.extend(state.mapper.settle(now));
                updates.push(Update::Status(Status::Idle));
            }
            if !ending.asked && (running || result.is_err()) {
                let message = match &result {
                    Err(e) if ending.stderr.trim().is_empty() => e.message.clone(),
                    _ => ending.last_words(),
                };
                updates.extend(state.mapper.turn_failed(ErrorKind::Process, message, now));
            }
            updates
        });
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    use ide_agent_core::testing;
    use ide_core::testing::scratch;
    use ide_process::Supervisor;
    use ide_thread::{EntryKind, Thread, ThreadId, ToolStatus, UserMessage};

    use super::*;
    use crate::{Event, Launch, Session};

    /// A session with a stand-in in `dir` that says nothing, and the events it tells. A folder that goes while the
    /// stand-in still starts ends it.
    fn session(dir: &Path) -> (Session, Receiver<Event>, Supervisor) {
        let script = testing::sleeper(dir, "agent");
        let mut launch = Launch::new(
            "stand-in",
            "Stand-in",
            script,
            Vec::new(),
            testing::env(&[]),
            dir.to_path_buf(),
        );
        launch.trusted = true;
        let supervisor = Supervisor::new();
        let (tx, rx) = channel();
        let thread = Thread::new(ThreadId::from("t"), launch.agent.clone(), launch.cwd.clone());
        let session = Session::start(&supervisor, launch, thread, move |event| drop(tx.send(event))).unwrap();
        (session, rx, supervisor)
    }

    #[test]
    fn a_panic_on_the_connection_s_thread_ends_the_session_and_stops_the_agent() {
        let dir = scratch("acp-connection-panic");
        let (session, rx, supervisor) = session(&dir);
        let shared = session.shared.clone();
        let end = || shared.core.end_after_panic(|| shared.finish(Ok(())));
        ide_core::panic::contain("acp test", || panic!("in the mapper"), end);
        assert!(testing::hears_end(&rx), "the tab hears the end");
        let stopped = supervisor.wait(shared.core.process(), Duration::from_secs(10));
        assert!(stopped.is_some(), "the agent is stopped and the supervisor forgets it");
    }

    #[test]
    fn the_end_of_the_agent_ends_the_tool_call_that_ran() {
        let dir = scratch("acp-end-tool");
        let (session, _events, _supervisor) = session(&dir);
        session.shared.core.update(|state| {
            let now = SystemTime::now();
            let (key, mut updates) = state.mapper.begin_turn(&UserMessage::default(), now).unwrap();
            state.mapper.prompt_sent(&key);
            let call = serde_json::json!({"sessionId": "s-1", "update": {
                "sessionUpdate": "tool_call", "toolCallId": "c1", "title": "ls", "kind": "execute",
                "status": "in_progress", "rawInput": {"command": "ls"}
            }});
            updates.extend(state.mapper.apply_json(&call, &mut state.caps, now).0);
            updates
        });
        session.shared.finish(Ok(()));
        let state = session.shared.core.state();
        let status = match state.thread.entry_by_key("c1").map(|entry| &entry.kind) {
            Some(EntryKind::ToolCall(call)) => Some(call.status.clone()),
            _ => None,
        };
        assert_eq!(status, Some(ToolStatus::Failed));
        assert_eq!(state.thread.status(), Status::Idle);
        assert!(state.mapper.turn.is_idle());
    }
}
