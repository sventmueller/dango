//! The model a new session runs with before its first turn names one (E407), against a stand-in for `claude` that
//! answers `initialize` as the recorded CLI did.

#![expect(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

use std::path::Path;
use std::sync::mpsc::{Receiver, channel};

use ide_agent_core::testing::{self, wait_for};
use ide_claude::{Event, Launch, Session};
use ide_core::testing::scratch;
use ide_process::Supervisor;
use ide_thread::{Thread, ThreadId};
use serde_json::{Value, json};

/// The recorded CLI's answer to `initialize`, as the stand-in's first request gets it.
fn recorded_answer() -> Value {
    let recorded = include_str!("fixtures/recorded_question.ndjson");
    let mut answer = recorded
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|frame| frame["response"]["response"].get("models").is_some())
        .unwrap();
    answer["response"]["request_id"] = json!("req-1");
    answer
}

/// A stand-in in `dir` that answers `initialize` as recorded, prints `frames` and keeps reading.
fn stand_in(dir: &Path, frames: &[Value]) -> Launch {
    let lines: String = std::iter::once(recorded_answer())
        .chain(frames.iter().cloned())
        .map(|frame| format!("{frame}\n"))
        .collect();
    std::fs::write(dir.join("output"), lines).unwrap();
    let script = testing::script(
        dir,
        "claude",
        "#!/bin/sh\nread -r first\ncat \"$OUTPUT\"\ncat > /dev/null\n",
    );
    let env = testing::env(&[("OUTPUT", &dir.join("output").to_string_lossy())]);
    Launch::new(script, env, dir)
}

fn start(launch: &Launch, supervisor: &Supervisor) -> (Session, Receiver<Event>) {
    let thread = Thread::new(ThreadId::new(), "claude", launch.cwd.clone());
    let (tx, rx) = channel();
    let session = Session::start(supervisor, launch, thread, move |event: Event| {
        let _ = tx.send(event);
    })
    .unwrap();
    (session, rx)
}

fn model(session: &Session) -> Option<String> {
    session.with_thread(|t| t.model().map(str::to_owned))
}

#[test]
fn a_new_session_knows_its_model_before_its_first_turn() {
    let supervisor = Supervisor::new();
    let dir = scratch("claude-opening-model");
    let (session, events) = start(&stand_in(&dir, &[]), &supervisor);
    wait_for(&events, |_| model(&session).is_some());
    assert_eq!(model(&session).as_deref(), Some("claude-opus-5-5"));

    let dir = scratch("claude-launched-model");
    let mut launch = stand_in(&dir, &[]);
    launch.model = Some("haiku".into());
    let (launched, events) = start(&launch, &supervisor);
    wait_for(&events, |_| model(&launched).is_some());
    assert_eq!(model(&launched).as_deref(), Some("haiku"));
    drop((session, launched));
}

#[test]
fn the_first_turn_names_the_model_it_runs() {
    let supervisor = Supervisor::new();
    let dir = scratch("claude-init-model");
    let init = json!({"type": "system", "subtype": "init", "session_id": "s-1", "cwd": "/w", "model": "claude-sonnet-5-5", "permissionMode": "default", "tools": []});
    let (session, events) = start(&stand_in(&dir, &[init]), &supervisor);
    wait_for(&events, |_| model(&session).as_deref() == Some("claude-sonnet-5-5"));
}
