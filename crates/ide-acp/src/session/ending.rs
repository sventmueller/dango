//! How a session ends: when its connection closes, as the agent exited or was stopped, and after a panic on the
//! thread that runs the connection, which is told as that end is, so the tab does not stay running.

use std::time::SystemTime;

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
        self.withdraw_asks();
        self.core.tell_end(|state, ending| {
            let running = state.thread.status() != Status::Idle;
            let now = SystemTime::now();
            let mut updates = Vec::new();
            if ending.asked && running {
                updates = state.mapper.settle(now);
                updates.push(Update::Status(Status::Idle));
            }
            if !ending.asked && (running || result.is_err()) {
                let message = match &result {
                    Err(e) if ending.stderr.trim().is_empty() => e.message.clone(),
                    _ => ending.last_words(),
                };
                updates = state.mapper.error(ErrorKind::Process, message, now);
                updates.push(Update::Status(Status::Idle));
            }
            updates
        });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use ide_process::Supervisor;
    use ide_thread::{Thread, ThreadId};

    use crate::{Event, Launch, Session};

    #[test]
    fn a_panic_on_the_connection_s_thread_ends_the_session_and_stops_the_agent() {
        let dir = ide_core::testing::scratch("acp-connection-panic");
        let script = dir.join("agent");
        std::fs::write(&script, "#!/bin/sh\nexec sleep 30\n").unwrap();
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let env = vec![("PATH".into(), "/usr/bin:/bin".into())];
        let mut launch = Launch::new("stand-in", "Stand-in", script, Vec::new(), env, dir.to_path_buf());
        launch.trusted = true;
        let supervisor = Supervisor::new();
        let (tx, rx) = channel();
        let thread = Thread::new(ThreadId::from("t"), launch.agent.clone(), launch.cwd.clone());
        let session = Session::start(&supervisor, launch, thread, move |event| drop(tx.send(event))).unwrap();
        let shared = session.shared.clone();
        let end = || shared.core.end_after_panic(|| shared.finish(Ok(())));
        ide_core::panic::contain("acp test", || panic!("in the mapper"), end);
        let ended = std::iter::from_fn(|| rx.recv_timeout(Duration::from_secs(10)).ok())
            .any(|event| matches!(event, Event::Ended { .. }));
        assert!(ended, "the tab hears the end");
        let stopped = supervisor.wait(shared.core.process(), Duration::from_secs(10));
        assert!(stopped.is_some(), "the agent is stopped and the supervisor forgets it");
    }
}
