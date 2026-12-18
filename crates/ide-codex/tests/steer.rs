//! Messages sent while a turn runs, against the stand-in server of this crate: into the turn, or after it where Codex
//! takes none.

mod common;

use std::time::Duration;

use common::{message, ready, wait};
use ide_codex::{AgentSession, Session};
use ide_thread::{EntryKind, Lane, Notice, Status};

fn kinds(session: &Session) -> Vec<EntryKind> {
    session.with_thread(|t| t.entries(&Lane::Main).iter().map(|e| e.kind.clone()).collect())
}

fn idle(session: &Session) -> bool {
    session.with_thread(|t| t.status() == Status::Idle)
}

#[test]
fn a_message_during_a_turn_steers_it() {
    let run = ready("basic", "steer");
    run.session.send(message("slow please")).unwrap();
    wait("the running turn", || {
        kinds(&run.session)
            .iter()
            .any(|k| matches!(k, EntryKind::AgentMessage(_)))
    });
    run.session.send(message("and the hidden ones")).unwrap();
    wait("the steer", || !run.last("turn/steer").is_null());
    let steer = run.last("turn/steer");
    assert_eq!(steer["params"]["expectedTurnId"], "turn-1");
    std::thread::sleep(Duration::from_millis(100));
    let users = kinds(&run.session)
        .iter()
        .filter(|k| matches!(k, EntryKind::UserMessage(_)))
        .count();
    assert_eq!(users, 2, "the echo of the steered message is not shown twice");
    let thread = run.session.snapshot();
    let rewinds: Vec<bool> = (thread.entries(&Lane::Main).iter())
        .filter(|e| matches!(e.kind, EntryKind::UserMessage(_)))
        .map(|e| thread.rewind_before(e.id).is_some())
        .collect();
    assert_eq!(rewinds, [true, false], "a rewind drops whole turns");
    run.session.cancel();
}

/// The user's messages the thread shows.
fn users(session: &Session) -> Vec<String> {
    (kinds(session).into_iter())
        .filter_map(|k| match k {
            EntryKind::UserMessage(m) => Some(m.text.clone()),
            _ => None,
        })
        .collect()
}

fn errors(session: &Session) -> bool {
    (kinds(session).iter()).any(|k| matches!(k, EntryKind::Notice(Notice::Error { .. })))
}

#[test]
fn a_message_the_ending_turn_refused_starts_the_next() {
    let run = ready("ends", "steer-ends");
    run.session.send(message("slow please")).unwrap();
    wait("the running turn", || {
        (kinds(&run.session).iter()).any(|k| matches!(k, EntryKind::AgentMessage(_)))
    });
    run.session.send(message("quick one")).unwrap();
    wait("the turn of the refused message", || {
        run.sent_methods().iter().filter(|m| *m == "turn/start").count() == 2 && idle(&run.session)
    });
    let (steer, start) = (run.last("turn/steer"), run.last("turn/start"));
    assert_eq!(start["params"]["input"], steer["params"]["input"]);
    assert_eq!(
        start["params"]["clientUserMessageId"], steer["params"]["clientUserMessageId"],
        "the same message"
    );
    assert_eq!(users(&run.session), ["slow please", "quick one"], "shown once");
    assert!(!errors(&run.session));
}

#[test]
fn messages_a_turn_takes_none_of_go_out_in_order_once_it_ended() {
    let run = ready("unsteerable", "steer-refused");
    run.session.send(message("slow please")).unwrap();
    wait("the running turn", || {
        (kinds(&run.session).iter()).any(|k| matches!(k, EntryKind::AgentMessage(_)))
    });
    let file = std::path::PathBuf::from(&run.last("thread/start")["params"]["cwd"].as_str().unwrap()).join("plan.md");
    std::fs::write(&file, "as it was sent").unwrap();
    let mut second = message("slow second");
    second.attachments.push(ide_thread::Attachment::File {
        path: "plan.md".into(),
        lines: None,
    });
    run.session.send(second).unwrap();
    run.session.send(message("third")).unwrap();
    wait("both refusals", || {
        run.sent_methods().iter().filter(|m| *m == "turn/steer").count() == 2
    });
    std::fs::write(&file, "changed since").unwrap();
    run.session.cancel();
    wait("the second as a turn and the third in it", || {
        run.sent_methods().iter().filter(|m| *m == "turn/steer").count() == 3
    });
    let start = run.last("turn/start").to_string();
    assert!(
        start.contains("slow second") && start.contains("as it was sent"),
        "{start}"
    );
    let steer = run.last("turn/steer");
    assert!(steer.to_string().contains("third"));
    assert_eq!(steer["params"]["expectedTurnId"], "turn-2");
    assert_eq!(users(&run.session), ["slow please", "slow second", "third"]);
    assert!(!errors(&run.session));
    run.session.cancel();
}
