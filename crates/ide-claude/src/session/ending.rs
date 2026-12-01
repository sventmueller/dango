//! The end of a session whose reader panicked: told as the end after the CLI's exit is, so the tab does not stay
//! running, and the CLI stopped, as nothing reads what it writes any more.

use ide_agent_core::END_GRACE;

use super::Shared;

impl Shared {
    /// Ends the session after a panic on its reading thread as `finish` does, and stops the CLI, which `finish`
    /// leaves running.
    pub(super) fn end_after_panic(&self) {
        self.core.end_after_panic(|| self.finish());
        self.core.supervisor().stop(self.core.process(), END_GRACE);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use ide_process::Supervisor;
    use ide_thread::{Thread, ThreadId};

    use crate::{AgentSession, Event, Launch, Session};

    #[test]
    fn a_panic_on_the_reading_thread_ends_the_session_and_stops_the_cli() {
        let dir = ide_core::testing::scratch("claude-reader-panic");
        let script = dir.join("claude");
        std::fs::write(&script, "#!/bin/sh\nexec sleep 30\n").unwrap();
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let launch = Launch::new(script, vec![("PATH".into(), "/usr/bin:/bin".into())], dir.to_path_buf());
        let supervisor = Supervisor::new();
        let (tx, rx) = channel();
        let thread = Thread::new(ThreadId::new(), "claude", dir.to_path_buf());
        let session = Session::start(&supervisor, &launch, thread, move |event| drop(tx.send(event))).unwrap();
        let shared = session.shared.clone();
        ide_core::panic::contain("claude test", || panic!("in the mapper"), || shared.end_after_panic());
        let ended = std::iter::from_fn(|| rx.recv_timeout(std::time::Duration::from_secs(10)).ok())
            .any(|event| matches!(event, Event::Ended { .. }));
        assert!(ended, "the tab hears the end");
        assert!(session.is_ended());
        let stopped = supervisor.wait(session.process_id(), std::time::Duration::from_secs(10));
        assert!(stopped.is_some(), "the CLI is stopped and the supervisor forgets it");
    }
}
