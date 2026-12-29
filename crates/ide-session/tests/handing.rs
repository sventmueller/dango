//! What becomes of a prompt between the hand-over and the agent's own sign that it took it, against a `claude` that
//! dies before or after the sign, and the gate a caller notes each prompt through (E474).

#![expect(
    clippy::unwrap_used,
    reason = "test helpers, which the allow-*-in-tests settings miss"
)]

mod support;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::explain::Explained;
use ide_session::{
    Acceptance, AgentPath, AgentSession, Delivery, Driver, Launch, Outcome, Prompt, SessionId, Signal, SubscriberId,
    TurnId, UserChoices, UserRule, Wait,
};
use ide_thread::{EntryKind, Lane, Notice};
use support::{Harness, folder};

/// A `claude` that notes each prompt in `heard` and then does what its text says: `take` echoes and answers it,
/// `take and die` echoes it and ends, `die` ends without a sign.
fn claude(dir: &Path) -> Launch {
    let body = r#"#!/bin/sh
here=$(dirname "$0")
while IFS= read -r frame; do
    case "$frame" in
        *'"type":"control_request"'*)
            id=$(printf '%s' "$frame" | sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
            printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":{"commands":[],"models":[],"account":{},"output_style":"default"}}}\n' "$id"
            ;;
        *'"type":"user"'*)
            printf '%s\n' "$frame" >> "$here/heard"
            uuid=$(printf '%s' "$frame" | sed -n 's/.*"uuid":"\([^"]*\)".*/\1/p')
            case "$frame" in *'"text":"take'*)
                printf '{"type":"user","uuid":"%s","isReplay":true,"message":{"role":"user","content":"x"}}\n' "$uuid"
            esac
            case "$frame" in *'die"'*) exit 0 ;; esac
            printf '{"type":"result","subtype":"success","is_error":false,"result":"done","session_id":"s"}\n'
            ;;
    esac
done
"#;
    let program = ide_core::testing::script(dir, "claude", body);
    let env = vec![("PATH".to_string(), "/usr/bin:/bin".to_string())];
    Launch::new(AgentPath::claude(program), dir, env, UserChoices::default())
}

struct Run {
    harness: Harness,
    session: SessionId,
    watcher: SubscriberId,
}

impl Run {
    fn start(dir: &Path) -> Run {
        let mut harness = Harness::new();
        let session = harness.registry.start(claude(dir), Box::new(UserRule)).unwrap();
        let watcher = harness.follow(session);
        harness.until(watcher, "the open session", |s| s.contains(&Signal::Ready));
        Run {
            harness,
            session,
            watcher,
        }
    }

    fn driver(&mut self) -> &mut Driver {
        self.harness.registry.get_mut(self.session).unwrap()
    }

    fn send(&mut self, text: &str) -> TurnId {
        self.driver().send(Prompt::new(text)).unwrap()
    }

    fn until_ended(&mut self) {
        self.harness.until(self.watcher, "the agent's end", |signals| {
            (signals.iter()).any(|signal| matches!(signal, Signal::Ended { .. }))
        });
    }

    fn notices(&mut self) -> Vec<String> {
        let thread = self.driver().thread();
        (thread.entries(&Lane::Main).iter())
            .filter_map(|entry| match &entry.kind {
                EntryKind::Notice(Notice::Info { text, .. }) => Some(text.clone()),
                _ => None,
            })
            .collect()
    }
}

#[test]
fn a_prompt_stays_open_where_claude_died_before_its_sign_and_is_taken_where_it_died_after() {
    let scratch = folder("handing-after");
    let mut run = Run::start(&scratch);
    let first = run.send("take this");
    assert_eq!(run.harness.end_of(run.watcher, first).outcome, Outcome::Succeeded);
    assert_eq!(run.driver().acceptance(first), Some(Acceptance::Taken));
    let after = run.send("take and die");
    run.until_ended();
    assert_eq!(run.driver().acceptance(after), Some(Acceptance::Taken));

    let scratch = folder("handing-before");
    let mut run = Run::start(&scratch);
    let before = run.send("die");
    run.until_ended();
    assert!(matches!(run.driver().delivery(before), Delivery::Sent(_)));
    assert_eq!(
        run.driver().acceptance(before),
        Some(Acceptance::Open),
        "it went out, which is no acceptance"
    );
}

#[test]
fn a_prompt_goes_only_once_the_gate_noted_it_and_waits_with_a_notice_until_then() {
    let scratch = folder("handing-gate");
    let mut run = Run::start(&scratch);
    let asked: Arc<Mutex<Vec<(TurnId, bool)>>> = Arc::default();
    let (seen, heard, full) = (Arc::clone(&asked), scratch.join("heard"), scratch.join("full"));
    std::fs::write(&full, "").unwrap();
    let room = full.clone();
    run.driver().gate_prompts(Box::new(move |turn| {
        seen.lock().unwrap().push((turn, heard.exists()));
        if room.exists() {
            return Err(Wait::Told(Explained("no room".into())));
        }
        Ok(())
    }));
    assert_eq!(run.driver().upcoming_turn().get(), 1);
    let turn = run.send("take this");
    assert_eq!(turn.get(), 1);
    assert_eq!(run.driver().delivery(turn), Delivery::Waiting);
    assert_eq!(run.driver().acceptance(turn), None, "never handed over");
    run.harness.flush(run.session);
    assert_eq!(run.notices(), ["no room"]);

    let taken_back = run.driver().withdraw(turn).expect("it did not go");
    assert_eq!(taken_back.message.text, "take this");
    assert_eq!(run.driver().delivery(turn), Delivery::Cancelled);
    assert_eq!(run.driver().turn(), None);

    let again = run.send("take that");
    std::fs::remove_file(&full).unwrap();
    assert_eq!(run.harness.end_of(run.watcher, again).outcome, Outcome::Succeeded);
    assert!(run.notices().is_empty(), "the notice goes with the prompt");
    assert!(
        asked.lock().unwrap().iter().all(|(_, heard)| !heard),
        "each time before the agent had anything"
    );
    let read = std::fs::read_to_string(scratch.join("heard")).unwrap();
    assert_eq!(read.lines().count(), 1, "the one taken back never went: {read}");
}

#[test]
fn a_prompt_being_noted_waits_silently_and_goes_with_the_flush_after_that() {
    let scratch = folder("handing-noting");
    let mut run = Run::start(&scratch);
    let noted = Arc::new(AtomicBool::new(false));
    let is_noted = Arc::clone(&noted);
    run.driver()
        .gate_prompts(Box::new(move |_| match is_noted.load(Ordering::SeqCst) {
            true => Ok(()),
            false => Err(Wait::Noting),
        }));
    let turn = run.send("take this");
    run.harness.flush(run.session);
    assert_eq!(run.driver().delivery(turn), Delivery::Waiting);
    assert_eq!(run.driver().turn(), Some(turn), "nothing overtakes it");
    assert!(run.notices().is_empty());
    noted.store(true, Ordering::SeqCst);
    run.harness.flush(run.session);
    assert_eq!(run.harness.end_of(run.watcher, turn).outcome, Outcome::Succeeded);
}

#[test]
fn a_prompt_held_back_as_its_agent_ends_goes_on_waiting_instead_of_being_refused() {
    let scratch = folder("handing-ended");
    let mut run = Run::start(&scratch);
    run.driver()
        .gate_prompts(Box::new(|_| Err(Wait::Told(Explained("no room".into())))));
    let held = run.send("take this");
    assert_eq!(run.driver().turn(), Some(held), "its turn is open though it did not go");
    let claude = run.driver().session::<ide_claude::Session>().cloned().unwrap();
    claude.stop(Duration::ZERO);
    run.until_ended();
    run.harness.flush(run.session);
    assert_eq!(run.driver().delivery(held), Delivery::Waiting);
    assert_eq!(run.driver().acceptance(held), None);
}
