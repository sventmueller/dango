//! A session whose agent never says anything, for tests that drive its state directly.

use agent_client_protocol::v1::schema as acp;
use ide_agent_core::testing;
use ide_core::testing::Scratch;
use ide_process::Supervisor;
use ide_thread::{Thread, ThreadId};

use super::Session;
use crate::Launch;

/// A session that opened nothing yet.
pub(super) fn silent(name: &str) -> (Session, Supervisor, Scratch) {
    let dir = ide_core::testing::scratch(name);
    let script = testing::sleeper(&dir, "agent");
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
    let thread = Thread::new(ThreadId::from("t"), "stand-in", dir.to_path_buf());
    let session = Session::start(&supervisor, launch, thread, |_| {}).unwrap();
    (session, supervisor, dir)
}

/// The agent says `text` in `session`.
pub(super) fn says(session: &str, text: &str) -> acp::SessionNotification {
    let chunk = acp::ContentChunk::new(acp::ContentBlock::from(text));
    acp::SessionNotification::new(session.to_string(), acp::SessionUpdate::AgentMessageChunk(chunk))
}
