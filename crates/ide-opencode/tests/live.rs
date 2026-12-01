//! The routes E203 added against the OpenCode installed on this Mac, with its own sign-ins: the lists and the
//! commands, read only, no prompt and no generated text, so nothing is paid. `make test-integration` runs it.

#![allow(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_opencode::{AgentSession, Launch, Session};
use ide_process::Supervisor;
use ide_thread::{Thread, ThreadId};

/// The `opencode` on this process's PATH or in Homebrew's folder.
fn program() -> Option<PathBuf> {
    let path = std::env::var("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain([PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin")])
        .map(|dir| dir.join("opencode"))
        .find(|candidate| candidate.is_file())
}

#[test]
#[ignore = "starts the installed opencode; make test-integration runs it"]
fn the_installed_opencode_answers_the_routes_of_the_new_commands() {
    let program = program().expect("opencode is installed");
    let dir = std::env::temp_dir().join(format!("ide-opencode-live-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let env: Vec<(String, String)> = std::env::vars().collect();
    let supervisor = Supervisor::new();
    let thread = Thread::new(ThreadId::from("live"), ide_opencode::AGENT, dir.clone());
    let session = Session::start(&supervisor, Launch::new(program, env, &dir), thread, |_| {}).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while !session.is_ready() {
        assert!(Instant::now() < deadline, "the server answers its handshake");
        std::thread::sleep(Duration::from_millis(100));
    }
    let session = Arc::new(session);
    let commands = session.commands().wait().unwrap();
    assert!(
        commands.iter().any(|c| c.name == "init"),
        "OpenCode lists its own commands: {commands:?}"
    );
    session.skills().wait().unwrap();
    session.plugins().wait().unwrap();
    session.check_plugins(None).wait().unwrap();
    session.saved_permissions().wait().unwrap();
    session.credentials().wait().unwrap();
    session.stop(Duration::from_secs(2));
    let _ = std::fs::remove_dir_all(&dir);
}
