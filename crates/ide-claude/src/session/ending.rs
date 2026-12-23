//! The end of a session: told once its output ended or its reader panicked, so the tab does not stay running, with
//! the CLI stopped, as nothing reads what it writes any more.

use std::time::SystemTime;

use super::{ControlError, Pending, RemoteControl, Shared};

/// Words in the CLI's output that mean it has no usable sign-in.
const SIGN_IN_HINTS: [&str; 3] = ["Not logged in", "Please run /login", "Invalid API key"];

impl Shared {
    /// The CLI's output ended: it exited or was stopped, or only closed its output.
    pub(super) fn finish(&self) {
        if !self.core.begin_end() {
            return;
        }
        self.writer.close();
        let pending: Vec<Pending> = self.lock_pending().drain().map(|(_, pending)| pending).collect();
        for pending in pending {
            pending.reply.answer(Err(ControlError::Closed));
        }
        // Also when the end was asked for, as a missing sign-in is told either way.
        self.core.await_stderr();
        let stderr = self.core.stderr();
        if let Some(hint) = SIGN_IN_HINTS.iter().find(|hint| stderr.contains(*hint)) {
            self.sign_in_required((*hint).to_string());
        }
        self.flush_later();
        self.core.tell_end(|state, ending| {
            state.remote = RemoteControl::Unavailable;
            let now = SystemTime::now();
            let mut updates = state.mapper.ended(now);
            if !ending.asked {
                let last = ending.stderr.lines().rev().find(|line| !line.trim().is_empty());
                updates.extend(state.mapper.exited(last.unwrap_or_default(), now));
            }
            updates
        });
    }

    /// Ends the session after a panic on its reading thread as `finish` does.
    pub(super) fn end_after_panic(&self) {
        self.core.end_after_panic(|| self.finish());
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use ide_agent_core::testing;
    use ide_process::Supervisor;
    use ide_thread::{Thread, ThreadId};

    use crate::{AgentSession, Launch, Session};

    #[test]
    fn a_panic_on_the_reading_thread_ends_the_session_and_stops_the_cli() {
        let dir = ide_core::testing::scratch("claude-reader-panic");
        let script = testing::sleeper(&dir, "claude");
        let launch = Launch::new(script, testing::env(&[]), dir.to_path_buf());
        let supervisor = Supervisor::new();
        let (tx, rx) = channel();
        let thread = Thread::new(ThreadId::new(), "claude", dir.to_path_buf());
        let session = Session::start(&supervisor, &launch, thread, move |event| drop(tx.send(event))).unwrap();
        let shared = session.shared.clone();
        ide_core::panic::contain("claude test", || panic!("in the mapper"), || shared.end_after_panic());
        assert!(testing::hears_end(&rx), "the tab hears the end");
        assert!(session.is_ended());
        let stopped = supervisor.wait(session.process_id(), std::time::Duration::from_secs(10));
        assert!(stopped.is_some(), "the CLI is stopped and the supervisor forgets it");
    }

    #[test]
    fn a_cli_that_only_closes_its_output_does_not_outlive_the_session() {
        let dir = ide_core::testing::scratch("claude-closed-output");
        let script = testing::script(&dir, "claude", "#!/bin/sh\nexec 1>&-\nexec sleep 30\n");
        let launch = Launch::new(script, testing::env(&[]), dir.to_path_buf());
        let supervisor = Supervisor::new();
        let (tx, rx) = channel();
        let thread = Thread::new(ThreadId::new(), "claude", dir.to_path_buf());
        let session = Session::start(&supervisor, &launch, thread, move |event| drop(tx.send(event))).unwrap();
        assert!(testing::hears_end(&rx), "the tab hears the end");
        let stopped = supervisor.wait(session.process_id(), std::time::Duration::from_secs(10));
        assert!(stopped.is_some(), "the CLI is stopped");
    }
}
