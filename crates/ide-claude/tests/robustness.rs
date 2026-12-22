//! The session against stand-ins for `claude` that misbehave: one that never answers, one that stops reading what the
//! app writes, one whose last frame lacks its newline or is cut off, and one whose token counts overflow.

#![expect(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use ide_agent_core::testing::{self, wait_for};
use ide_claude::{
    AgentSession, ClaudeError, ControlError, Event, Launch, ModelSwitch, Session, SessionError, TaskStops,
};
use ide_core::testing::{eventually, eventually_ok, scratch};
use ide_process::Supervisor;
use ide_thread::{EntryKind, Lane, Thread, ThreadId, UserMessage};
use serde_json::{Value, json};

const WAIT: Duration = Duration::from_secs(10);

/// How long a control request waits for its answer in these tests; `initialize` waits as long, so a busy machine must still answer it in time.
const SHORT: Duration = Duration::from_secs(2);

/// A stand-in in `dir` that keeps the first line it reads, prints `output` as it is, then runs `then`.
fn stand_in(dir: &Path, output: &str, then: &str) -> Launch {
    std::fs::write(dir.join("output"), output).unwrap();
    let script = testing::script(
        dir,
        "claude",
        &format!("#!/bin/sh\nread -r first\nprintf '%s\\n' \"$first\" > \"$OUT\"\ncat \"$OUTPUT\"\n{then}\n"),
    );
    let env = testing::env(&[
        ("OUTPUT", &dir.join("output").to_string_lossy()),
        ("OUT", &dir.join("written.ndjson").to_string_lossy()),
    ]);
    let mut launch = Launch::new(script, env, dir);
    launch.control_timeout = Some(SHORT);
    launch
}

/// The answer to `initialize`, as a line.
fn initialized() -> String {
    let answer = json!({"commands": [], "models": [], "account": {"subscriptionType": "pro", "apiProvider": "firstParty"}, "output_style": "default"});
    format!(
        "{}\n",
        json!({"type": "control_response", "response": {"subtype": "success", "request_id": "req-1", "response": answer}})
    )
}

fn assistant(text: &str) -> String {
    json!({"type": "assistant", "message": {"id": "m1", "content": [{"type": "text", "text": text}]}, "parent_tool_use_id": null})
        .to_string()
}

fn start(launch: &Launch, supervisor: &Supervisor) -> (Session, Receiver<Event>) {
    let (tx, rx) = channel();
    let thread = Thread::new(ThreadId::new(), "claude", launch.cwd.clone());
    let session = Session::start(supervisor, launch, thread, move |event| {
        let _ = tx.send(event);
    })
    .unwrap();
    (session, rx)
}

/// Waits until the stand-in kept a frame `want` accepts.
fn wait_written(dir: &Path, want: impl Fn(&Value) -> bool) {
    eventually_ok(WAIT, || {
        let text = std::fs::read_to_string(dir.join("written.ndjson")).unwrap_or_default();
        let got = text
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .any(|f| want(&f));
        if got {
            Ok(())
        } else {
            Err(format!("the stand-in never got the frame: {text}"))
        }
    });
}

fn says(session: &Session, text: &str) -> bool {
    session.with_thread(|t| {
        t.entries(&Lane::Main)
            .iter()
            .any(|e| matches!(&e.kind, EntryKind::AgentMessage(m) if m.markdown == text))
    })
}

#[test]
fn an_initialize_that_is_never_answered_is_reported_and_withdrawn() {
    let dir = scratch("claude-hung-initialize");
    let launch = stand_in(&dir, "", "cat >> \"$OUT\"");
    let supervisor = Supervisor::new();
    let (session, rx) = start(&launch, &supervisor);
    let failed = wait_for(&rx, |e| matches!(e, Event::Failed(_)));
    assert!(
        matches!(failed, Event::Failed(SessionError::NotStarted(_))),
        "{failed:?}"
    );
    wait_written(&dir, |f| {
        f["type"] == "control_cancel_request" && f["request_id"] == "req-1"
    });
    session.stop(Duration::from_millis(100));
}

#[test]
fn an_unanswered_control_request_times_out_for_a_waiter_and_a_callback() {
    let dir = scratch("claude-unanswered");
    let launch = stand_in(&dir, &initialized(), "cat >> \"$OUT\"");
    let supervisor = Supervisor::new();
    let (session, rx) = start(&launch, &supervisor);
    wait_for(&rx, |e| matches!(e, Event::Capabilities));
    let asked = Instant::now();
    assert_eq!(session.interrupt().wait(), Err(ControlError::Timeout));
    assert!(asked.elapsed() < WAIT / 2, "waited {:?}", asked.elapsed());
    let (tx, answered) = channel();
    session.set_model(Some("haiku")).then(move |result| {
        let _ = tx.send(result);
    });
    assert_eq!(answered.recv_timeout(WAIT).unwrap(), Err(ControlError::Timeout));
    wait_written(&dir, |f| {
        f["type"] == "control_cancel_request" && f["request_id"] == "req-3"
    });
    assert!(!session.is_ended(), "a timeout does not end the session");
    session.stop(Duration::from_millis(100));
}

#[test]
fn the_calls_nobody_waits_for_tell_their_failure_and_an_ended_session_refuses_them() {
    use ide_core::explain::Explain;

    let dir = scratch("claude-unanswered-calls");
    let launch = stand_in(&dir, &initialized(), "cat >> \"$OUT\"");
    let supervisor = Supervisor::new();
    let (session, rx) = start(&launch, &supervisor);
    wait_for(&rx, |e| matches!(e, Event::Capabilities));
    assert_eq!(ModelSwitch::set_model(&session, "haiku"), Ok(()));
    assert!(TaskStops::stop_task(&session, "bash1"));
    AgentSession::cancel(&session);
    for call in ["set_model", "stop_task"] {
        let failed = wait_for(&rx, |e| matches!(e, Event::Failed(_)));
        let timed_out = Event::Failed(SessionError::Own(ClaudeError::Control(ControlError::Timeout)));
        assert_eq!(failed, timed_out, "{call}");
    }
    session.stop(Duration::from_millis(100));
    wait_for(&rx, |e| matches!(e, Event::Ended { .. }));
    let refused = ModelSwitch::set_model(&session, "haiku").unwrap_err();
    assert_eq!(refused.kind, ide_agent_core::ErrorKind::Closed);
    assert_eq!(refused.text, SessionError::Closed.explain());
    assert!(
        !TaskStops::stop_task(&session, "bash1"),
        "nothing to stop in an ended session"
    );
}

#[test]
fn a_cli_that_stops_reading_congests_and_its_requests_fail_at_once() {
    let dir = scratch("claude-congested");
    let launch = stand_in(&dir, &initialized(), "sleep 60");
    let supervisor = Supervisor::new();
    let (session, rx) = start(&launch, &supervisor);
    wait_for(&rx, |e| matches!(e, Event::Capabilities));
    let message = UserMessage {
        text: "x".repeat(4096),
        ..UserMessage::default()
    };
    let mut sent = 0;
    let refused = loop {
        match session.send(message.clone()) {
            Ok(_) => sent += 1,
            Err(error) => break error,
        }
        assert!(sent < 10_000, "the queue never filled");
    };
    assert_eq!(refused, SessionError::Own(ClaudeError::Congested));
    let asked = Instant::now();
    assert_eq!(session.interrupt().wait(), Err(ControlError::Congested));
    assert!(asked.elapsed() < SHORT, "waited {:?}", asked.elapsed());
    session.stop(Duration::from_millis(100));
    wait_for(&rx, |e| matches!(e, Event::Ended { .. }));
}

#[test]
fn the_last_frame_counts_without_its_newline_and_a_cut_off_one_is_dropped() {
    let dir = scratch("claude-last-line");
    let launch = stand_in(&dir, &format!("{}{}", initialized(), assistant("Bye")), "exit 0");
    let supervisor = Supervisor::new();
    let (session, rx) = start(&launch, &supervisor);
    wait_for(&rx, |e| matches!(e, Event::Ended { .. }));
    assert!(says(&session, "Bye"));

    let dir = scratch("claude-cut-off");
    let whole = assistant("Hello");
    let cut = &assistant("Lost")[..30];
    let launch = stand_in(&dir, &format!("{}{whole}\n{cut}", initialized()), "exit 0");
    let (session, rx) = start(&launch, &supervisor);
    wait_for(&rx, |e| matches!(e, Event::Ended { .. }));
    assert!(says(&session, "Hello"));
    assert!(!says(&session, "Lost"));
}

/// An assistant frame with the most tokens a count can hold and then some.
fn overflowing() -> String {
    json!({"type": "assistant", "message": {"id": "m0", "content": [{"type": "text", "text": "Huge"}], "usage": {"input_tokens": u64::MAX, "cache_read_input_tokens": 1, "output_tokens": 1}}, "parent_tool_use_id": null})
        .to_string()
}

#[test]
fn token_counts_beyond_what_a_count_holds_neither_stop_the_reader_nor_the_session() {
    let dir = scratch("claude-overflow");
    let output = format!("{}{}\n{}\n", initialized(), overflowing(), assistant("After"));
    let launch = stand_in(&dir, &output, "sleep 30");
    let supervisor = Supervisor::new();
    let (session, _rx) = start(&launch, &supervisor);
    eventually(WAIT, "the frame after the large count was never read", || {
        says(&session, "After")
    });
    assert_eq!(session.with_thread(|t| t.usage().context_used), Some(u64::MAX));
    assert!(!session.is_ended());
    session.stop(Duration::from_millis(100));
}
