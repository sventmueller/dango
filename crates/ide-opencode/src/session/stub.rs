//! A session whose process only sleeps and which has no server, for tests that drive its state and events directly.

use ide_agent_core::testing;
use ide_core::testing::Scratch;
use ide_process::Supervisor;
use ide_thread::{EntryKind, Thread, ThreadId};

use super::{Event, Launch, Session};

/// The session's own id in [`idle`].
pub(super) const OWN: &str = "ses_own";

/// A session that is open as `OWN` without a server: every call to it fails as closed.
pub(super) fn idle(name: &str) -> (Session, Supervisor, Scratch) {
    heard(name, |_| {})
}

/// [`idle`] with `hear` for its events.
pub(super) fn heard(name: &str, hear: impl Fn(Event) + Send + Sync + 'static) -> (Session, Supervisor, Scratch) {
    let dir = ide_core::testing::scratch(name);
    let script = testing::sleeper(&dir, "opencode");
    let mut launch = Launch::new(script, testing::env(&[]), dir.to_path_buf());
    launch.version = Some(crate::TESTED);
    let supervisor = Supervisor::new();
    let thread = Thread::new(ThreadId::from("t"), crate::AGENT, dir.to_path_buf());
    let session = Session::start(&supervisor, launch, thread, hear).unwrap();
    session.shared.core.state().session_id = Some(OWN.to_string());
    (session, supervisor, dir)
}

/// The kind of the entry `key` of the session's thread.
pub(super) fn entry(session: &Session, key: &str) -> Option<EntryKind> {
    session.with_thread(|t| t.entry_by_key(key).map(|e| e.kind.clone()))
}
