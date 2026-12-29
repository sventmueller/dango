use std::sync::mpsc::RecvTimeoutError;

use super::*;
use crate::sessions;
use crate::testing::{Server, WAIT, end, local, start_claude, thread};

fn question() -> Question {
    Question {
        guarded: false,
        tool: "push",
        title: "Push?".into(),
        detail: None,
        command: Some("git push".into()),
        always: Some("shop".into()),
    }
}

fn pending(agents: &Agents, session: u64) -> Option<PermissionRequest> {
    let thread = thread(agents, session);
    let entry = thread.pending_requests().first().map(|entry| entry.kind.clone());
    match entry {
        Some(EntryKind::PermissionRequest(card)) => Some(card),
        _ => None,
    }
}

fn reply(agents: &Agents, session: u64, request: &str, answer: PermissionReply) -> Option<SessionReply> {
    let command = Command::AnswerPermission {
        request: request.into(),
        answer,
    };
    sessions::ask_command(agents, session, command, &local()).reply()
}

#[test]
fn the_user_answers_the_servers_question_in_the_thread() {
    let dir = ide_core::testing::Scratch::new("asking-answered");
    let server = Server::new();
    let agents = server.agents();
    let session = start_claude(agents, dir.path());
    let deny = PermissionReply::Deny {
        reason: Some("later".into()),
        stop: false,
    };
    for (answer, verdict) in [
        (PermissionReply::Option(0), Verdict::Once),
        (PermissionReply::Option(1), Verdict::Always),
        (PermissionReply::Option(2), Verdict::Refused(None)),
        (deny, Verdict::Refused(Some("later".into()))),
    ] {
        let waiting = agents.ask_user(session, question());
        assert_eq!(thread(agents, session).status(), Status::RequiresAction);
        let card = pending(agents, session).expect("it waits");
        assert!(card.is_of_app() && card.options.len() == 3);
        let answered = reply(agents, session, &card.request_id, answer.clone());
        assert!(matches!(answered, Some(SessionReply::Answered(Ok(())))), "{answered:?}");
        assert_eq!(waiting.answer.try_recv(), Ok(verdict));
        assert_eq!(pending(agents, session), None);
        let twice = reply(agents, session, &card.request_id, answer);
        assert!(matches!(twice, Some(SessionReply::Answered(Err(_)))), "{twice:?}");
    }
    end(agents, session);
}

#[test]
fn a_question_nobody_needs_leaves_the_thread_and_one_of_an_ended_session_is_let_go() {
    let dir = ide_core::testing::Scratch::new("asking-withdrawn");
    let server = Server::new();
    let agents = server.agents();
    let session = start_claude(agents, dir.path());
    let waiting = agents.ask_user(session, question());
    agents.withdraw(&waiting);
    assert_eq!(waiting.answer.recv_timeout(WAIT), Err(RecvTimeoutError::Disconnected));
    assert_eq!(pending(agents, session), None);

    let waiting = agents.ask_user(session, question());
    assert!(pending(agents, session).is_some());
    end(agents, session);
    assert_eq!(waiting.answer.recv_timeout(WAIT), Err(RecvTimeoutError::Disconnected));
    let late = agents.ask_user(session, question());
    assert_eq!(late.answer.recv_timeout(WAIT), Err(RecvTimeoutError::Disconnected));
}

#[test]
fn only_an_answer_the_card_offers_counts_and_a_changed_command_runs_nothing() {
    let dir = ide_core::testing::Scratch::new("asking-odd");
    let server = Server::new();
    let agents = server.agents();
    let (session, other) = (start_claude(agents, dir.path()), start_claude(agents, dir.path()));
    let mut asked = question();
    asked.always = None;
    let waiting = agents.ask_user(session, asked);
    let card = pending(agents, session).expect("it waits");
    let refused = |session: u64, answer: PermissionReply| {
        let answered = reply(agents, session, &card.request_id, answer);
        assert!(matches!(answered, Some(SessionReply::Answered(Err(_)))), "{answered:?}");
        assert!(waiting.answer.try_recv().is_err());
    };
    refused(other, PermissionReply::Option(0));
    refused(session, PermissionReply::Option(9));
    let always = PermissionReply::Allow {
        input: None,
        always: vec![0],
    };
    refused(session, always);
    assert!(pending(agents, session).is_some(), "the question still stands");

    let edited = PermissionReply::Allow {
        input: Some(serde_json::json!({"command": "git push --dry-run"})),
        always: Vec::new(),
    };
    let answered = reply(agents, session, &card.request_id, edited);
    assert!(matches!(answered, Some(SessionReply::Answered(Ok(())))), "{answered:?}");
    let verdict = waiting.answer.try_recv();
    assert!(
        matches!(&verdict, Ok(Verdict::Refused(Some(why))) if why.contains("--dry-run")),
        "{verdict:?}"
    );
    end(agents, session);
    end(agents, other);
}

#[test]
fn a_stopped_turn_takes_its_questions_back() {
    let dir = ide_core::testing::Scratch::new("asking-stopped");
    let server = Server::new();
    let agents = server.agents();
    let session = start_claude(agents, dir.path());
    let waiting = agents.ask_user(session, question());
    let card = pending(agents, session).expect("it waits");
    assert!(
        sessions::ask_command(agents, session, Command::StopTurn, &local())
            .reply()
            .is_some()
    );
    assert_eq!(waiting.answer.recv_timeout(WAIT), Err(RecvTimeoutError::Disconnected));
    assert_eq!(pending(agents, session), None);
    let late = reply(agents, session, &card.request_id, PermissionReply::Option(0));
    assert!(matches!(late, Some(SessionReply::Answered(Err(_)))), "{late:?}");
    end(agents, session);
}

#[test]
fn a_thread_without_an_agent_asks_and_does_no_work() {
    let dir = ide_core::testing::Scratch::new("asking-alone");
    let server = Server::new();
    let agents = server.agents();
    let (tell, started) = channel();
    let answer = Box::new(move |answer: Result<u64, _>| drop(tell.send(answer)));
    agents.start_asking(dir.path().to_owned(), "claude", answer);
    let session = started.recv_timeout(WAIT).expect("an answer").expect("it starts");
    assert_eq!(thread(agents, session).agent(), "claude");
    let waiting = agents.ask_user(session, question());
    let card = pending(agents, session).expect("it waits");
    reply(agents, session, &card.request_id, PermissionReply::Option(0));
    assert_eq!(waiting.answer.try_recv(), Ok(Verdict::Once));
    assert!(sessions::works(agents, session).is_some());
    end(agents, session);
}
