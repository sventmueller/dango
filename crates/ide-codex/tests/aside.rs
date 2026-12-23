//! Side questions (`/btw`) against the stand-in: the answer is collected from an ephemeral side thread, whose
//! request is declined at once, whose notifications never reach the thread or the subagent buffer, and which is left
//! with `thread/unsubscribe`; on a server of its own and on the shared one.

#![expect(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

mod common;

use common::{Run, answer, check, message, ready, ready_shared, wait};
use ide_codex::test_server::{ASIDE_ANSWER, ASIDE_ASK, THREAD};
use ide_thread::{Lane, Status};
use serde_json::Value;

/// Runs one turn to its completion, so a side question can fork it.
fn complete_a_turn(run: &Run) {
    run.session.send(message("quick")).unwrap();
    wait("the completed turn", || {
        run.session.with_thread(|t| t.status() == Status::Idle) && run.sent_methods().iter().any(|m| m == "turn/start")
    });
}

fn requests<'a>(sent: &'a [Value], method: &str) -> Vec<&'a Value> {
    sent.iter()
        .filter(|m| m["method"] == method && m.get("id").is_some())
        .collect()
}

/// What a side question leaves behind: its request declined, its thread unsubscribed, nothing in the thread.
fn assert_left_alone(run: &Run, side: &str) {
    wait("the unsubscription", || {
        requests(&run.sent(), "thread/unsubscribe")
            .iter()
            .any(|m| m["params"]["threadId"] == side)
    });
    let sent = run.sent();
    let declined: Vec<&Value> = sent.iter().filter(|m| m["id"] == ASIDE_ASK).collect();
    assert!(!declined.is_empty(), "the side request is answered");
    assert!(
        declined.iter().all(|m| m["result"]["decision"] == "decline"),
        "{declined:?}"
    );
    assert_eq!(
        run.session.buffered_notifications(),
        0,
        "nothing of the side thread was buffered"
    );
    run.session.with_thread(|t| {
        assert!(t.subagents().is_empty(), "the side thread is no subagent");
        assert!(
            t.pending_requests().is_empty(),
            "the side request is not deferred or shown"
        );
        let main = format!(
            "{:?}",
            t.entries(&Lane::Main).iter().map(|e| &e.kind).collect::<Vec<_>>()
        );
        assert!(!main.contains(ASIDE_ANSWER), "the answer stays out of the thread");
    });
    for request in sent.iter().filter(|m| m.get("id").is_some()) {
        match request["method"].as_str() {
            Some("thread/fork") => check("ThreadForkParams", &request["params"], true),
            Some("thread/start") => check("ThreadStartParams", &request["params"], true),
            Some("thread/unsubscribe") => check("ThreadUnsubscribeParams", &request["params"], true),
            _ => {}
        }
    }
}

#[test]
fn a_side_question_forks_the_last_completed_turn_and_collects_the_answer() {
    let run = ready("basic", "aside-fork");
    complete_a_turn(&run);
    assert!(!run.session.is_asking_aside());
    let answered = answer(run.session.ask_aside("Why this way?")).unwrap();
    assert_eq!(answered, ASIDE_ANSWER);
    let fork = run.last("thread/fork")["params"].clone();
    assert_eq!(fork["threadId"], THREAD);
    assert_eq!(fork["ephemeral"], true);
    assert_eq!(fork["excludeTurns"], true);
    assert_eq!(fork["lastTurnId"], "turn-1");
    assert_eq!(fork["approvalPolicy"], "never");
    assert_eq!(fork["sandbox"], "read-only");
    let turn = requests(&run.sent(), "turn/start").last().copied().cloned().unwrap();
    assert_eq!(turn["params"]["threadId"], "thr_aside_1");
    assert_eq!(turn["params"]["input"][0]["text"], "Why this way?");
    assert_left_alone(&run, "thr_aside_1");
    assert!(!run.session.is_asking_aside());
}

#[test]
fn without_a_completed_turn_the_side_question_starts_an_ephemeral_thread() {
    let run = ready("basic", "aside-start");
    assert_eq!(answer(run.session.ask_aside("What is here?")).unwrap(), ASIDE_ANSWER);
    let sent = run.sent();
    assert!(requests(&sent, "thread/fork").is_empty());
    let starts = requests(&sent, "thread/start");
    assert_eq!(starts.len(), 2, "the session's thread and the side thread");
    let side = &starts[1]["params"];
    assert_eq!(side["ephemeral"], true);
    assert_eq!(side["approvalPolicy"], "never");
    assert_eq!(side["sandbox"], "read-only");
    assert!(side.get("threadId").is_none());
    assert_left_alone(&run, "thr_aside_1");
}

#[test]
fn a_second_question_waits_for_the_first() {
    let run = ready("basic", "aside-queue");
    complete_a_turn(&run);
    let first = run.session.ask_aside("First?");
    let second = run.session.ask_aside("Second?");
    assert!(run.session.is_asking_aside());
    assert_eq!(answer(first).unwrap(), ASIDE_ANSWER);
    assert_eq!(answer(second).unwrap(), ASIDE_ANSWER);
    assert_left_alone(&run, "thr_aside_2");
    let methods: Vec<(String, Value)> = run
        .sent()
        .into_iter()
        .filter(|m| m.get("id").is_some() && m["method"].is_string())
        .map(|m| {
            (
                m["method"].as_str().unwrap().to_string(),
                m["params"]["threadId"].clone(),
            )
        })
        .collect();
    let position = |method: &str, thread: &str| methods.iter().position(|(m, t)| m == method && *t == thread);
    let first_left = position("thread/unsubscribe", "thr_aside_1").unwrap();
    let second_fork = methods
        .iter()
        .enumerate()
        .filter(|(_, (m, _))| m == "thread/fork")
        .nth(1)
        .map(|(n, _)| n)
        .unwrap();
    assert!(
        first_left < second_fork,
        "the second question starts after the first ended: {methods:?}"
    );
    assert!(position("turn/start", "thr_aside_2").is_some());
}

#[test]
fn on_the_shared_server_the_side_thread_is_no_other_clients_thread() {
    let run = ready_shared("aside-shared");
    complete_a_turn(&run);
    assert_eq!(answer(run.session.ask_aside("Shared?")).unwrap(), ASIDE_ANSWER);
    assert_left_alone(&run, "thr_aside_1");
}
