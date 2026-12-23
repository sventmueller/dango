use std::time::Duration;

use ide_agent_core::AgentSession;
use ide_thread::{Activity, EntryKind, Notice, Question, QuestionItem, RequestState, Status, Thread};
use serde_json::json;

use super::super::events::on_event;
use super::super::stub::{OWN, entry, idle};
use super::*;

fn event(kind: &str, data: Value) -> Value {
    json!({"type": kind, "data": data})
}

fn permission(id: &str, session: &str) -> Value {
    event(
        "permission.asked",
        json!({"id": id, "sessionID": session, "action": "shell", "resources": ["ls"]}),
    )
}

fn state_of(session: &Session, key: &str) -> Option<RequestState> {
    match entry(session, key)? {
        EntryKind::PermissionRequest(p) => Some(p.state),
        EntryKind::Question(q) => Some(q.state),
        _ => None,
    }
}

fn sending(session: &Session, id: &str) -> Option<Decision> {
    session.shared.core.state().asks.get(id).and_then(|o| o.sending.clone())
}

fn until(what: &str, done: impl Fn() -> bool) {
    ide_core::testing::eventually(Duration::from_secs(10), &format!("no {what}"), done);
}

fn once() -> Decision {
    Decision::Allowed {
        always: false,
        edited: false,
    }
}

#[test]
fn a_failed_answer_leaves_the_request_waiting_and_answerable_with_a_notice() {
    let (session, _supervisor, _dir) = idle("opencode-answer-fails");
    on_event(&session.shared, &permission("per_1", OWN));
    assert_eq!(state_of(&session, "permission-per_1"), Some(RequestState::Pending));
    session.answer("per_1", Choice::Option(0)).unwrap();
    until("failed answer", || sending(&session, "per_1").is_none());
    assert_eq!(state_of(&session, "permission-per_1"), Some(RequestState::Pending));
    assert!(
        session.with_thread(|t| t
            .entries(&ide_thread::Lane::Main)
            .iter()
            .any(|e| matches!(e.kind, EntryKind::Notice(Notice::Error { .. })))),
        "the failure is told"
    );
    assert!(
        session.shared.core.state().asks.contains("per_1"),
        "it takes another answer"
    );
}

#[test]
fn an_answer_on_its_way_takes_no_second_one_and_is_decided_once_the_server_took_it() {
    let (session, _supervisor, _dir) = idle("opencode-answer-sent");
    on_event(
        &session.shared,
        &event("session.execution.started", json!({"sessionID": OWN})),
    );
    on_event(&session.shared, &permission("per_1", OWN));
    session.shared.core.state().asks.get_mut("per_1").unwrap().sending = Some(once());
    assert_eq!(
        session.answer("per_1", Choice::Option(1)),
        Err(SessionError::UnknownRequest("per_1".into()))
    );
    assert_eq!(state_of(&session, "permission-per_1"), Some(RequestState::Pending));
    answered(&session.shared, "per_1", &Ok(Value::Null));
    assert_eq!(
        state_of(&session, "permission-per_1"),
        Some(RequestState::Decided(once()))
    );
    assert!(session.shared.core.state().asks.is_empty());
    assert_eq!(
        session.with_thread(Thread::status),
        Status::Running,
        "the turn that waited goes on"
    );
}

#[test]
fn the_stream_telling_the_answer_first_decides_it_once_as_sent() {
    let (session, _supervisor, _dir) = idle("opencode-answer-stream-first");
    let form = json!({"id": "frm_1", "sessionID": OWN, "title": "Colour",
        "fields": [{"key": "color", "type": "string", "title": "Which colour?"}]});
    on_event(&session.shared, &event("form.created", json!({"form": form})));
    let answers = vec![Answer {
        question: "Which colour?".into(),
        answer: "red".into(),
    }];
    session.shared.core.state().asks.get_mut("frm_1").unwrap().sending = Some(Decision::Answered(answers.clone()));
    on_event(
        &session.shared,
        &event(
            "form.replied",
            json!({"id": "frm_1", "sessionID": OWN, "answer": {"color": "red"}}),
        ),
    );
    let decided = Some(RequestState::Decided(Decision::Answered(answers)));
    assert_eq!(state_of(&session, "question-frm_1"), decided);
    answered(&session.shared, "frm_1", &Ok(Value::Null));
    assert_eq!(state_of(&session, "question-frm_1"), decided, "decided once");
}

#[test]
fn a_rejection_nobody_here_sent_withdraws_the_request_and_an_answer_elsewhere_decides_it() {
    let (session, _supervisor, _dir) = idle("opencode-answer-elsewhere");
    on_event(
        &session.shared,
        &event("session.execution.started", json!({"sessionID": OWN})),
    );
    on_event(&session.shared, &permission("per_1", OWN));
    on_event(&session.shared, &permission("per_2", OWN));
    let replied = |id: &str, reply: &str| {
        event(
            "permission.replied",
            json!({"sessionID": OWN, "requestID": id, "reply": reply}),
        )
    };
    on_event(&session.shared, &replied("per_1", "reject"));
    assert_eq!(state_of(&session, "permission-per_1"), Some(RequestState::Withdrawn));
    on_event(&session.shared, &replied("per_2", "once"));
    assert_eq!(
        state_of(&session, "permission-per_2"),
        Some(RequestState::Decided(once()))
    );
    assert_eq!(session.with_thread(Thread::status), Status::Running);
}

#[test]
fn the_end_of_a_turn_withdraws_what_waits_but_keeps_an_answer_on_its_way() {
    let (session, _supervisor, _dir) = idle("opencode-answer-orphans");
    on_event(&session.shared, &permission("per_1", OWN));
    on_event(&session.shared, &permission("per_2", OWN));
    session.shared.core.state().asks.get_mut("per_2").unwrap().sending = Some(once());
    let preview = EntryKind::Question(Question {
        request_id: None,
        tool_call: "call_q".into(),
        items: vec![QuestionItem {
            header: None,
            question: "Which?".into(),
            options: Vec::new(),
            multi_select: false,
        }],
        state: RequestState::Pending,
        answered_by: None,
    });
    session.shared.core.apply(vec![crate::mapping::put(
        "preview".into(),
        std::time::SystemTime::now(),
        preview,
    )]);
    on_event(
        &session.shared,
        &event(
            "session.execution.interrupted",
            json!({"sessionID": OWN, "reason": "user"}),
        ),
    );
    assert_eq!(state_of(&session, "permission-per_1"), Some(RequestState::Withdrawn));
    assert_eq!(state_of(&session, "preview"), Some(RequestState::Withdrawn));
    assert_eq!(state_of(&session, "permission-per_2"), Some(RequestState::Pending));
    answered(&session.shared, "per_2", &Ok(Value::Null));
    assert_eq!(
        state_of(&session, "permission-per_2"),
        Some(RequestState::Decided(once()))
    );
    assert_eq!(
        session.with_thread(Thread::status),
        Status::Idle,
        "the ended turn does not run again"
    );
}

#[test]
fn a_subagent_s_request_waits_labelled_and_its_answer_goes_to_the_subagent_s_session() {
    let (session, _supervisor, _dir) = idle("opencode-answer-subagent");
    on_event(
        &session.shared,
        &event(
            "session.created",
            json!({"sessionID": "ses_child", "parentID": OWN, "title": "Explore the tests"}),
        ),
    );
    on_event(
        &session.shared,
        &event(
            "session.created",
            json!({"sessionID": "ses_grandchild", "parentID": "ses_child"}),
        ),
    );
    on_event(&session.shared, &permission("per_c", "ses_grandchild"));
    let Some(EntryKind::PermissionRequest(asked)) = entry(&session, "permission-per_c") else {
        panic!("the subagent's request is shown")
    };
    assert_eq!(asked.state, RequestState::Pending);
    assert!(asked.description.is_some_and(|d| d.contains("ses_grandchild")));
    let offer = session.shared.core.state().asks.get("per_c").cloned().unwrap();
    assert_eq!(offer.session.as_deref(), Some("ses_grandchild"));
    assert_eq!(
        session
            .shared
            .request_path(offer.session.as_deref(), "/permission/per_c/reply"),
        Ok("/api/session/ses_grandchild/permission/per_c/reply".into())
    );
    on_event(&session.shared, &permission("per_own", OWN));
    on_event(
        &session.shared,
        &event("session.execution.succeeded", json!({"sessionID": "ses_grandchild"})),
    );
    assert_eq!(state_of(&session, "permission-per_c"), Some(RequestState::Withdrawn));
    assert_eq!(
        state_of(&session, "permission-per_own"),
        Some(RequestState::Pending),
        "the subagent's end leaves the session's own request"
    );
}

#[test]
fn a_compaction_shows_from_the_request_until_it_failed_and_cancelling_ends_it() {
    let (session, _supervisor, _dir) = idle("opencode-answer-compaction");
    let activity = || session.with_thread(Thread::activity);
    assert!(session.compact().wait().is_err(), "no server to take it");
    until("the cleared activity", || activity().is_none());
    let updates = session.shared.core.state().mapper.set_compacting(true);
    session.shared.core.apply(updates);
    assert_eq!(activity(), Some(Activity::Compacting));
    session.cancel();
    assert_eq!(activity(), None);
}

#[test]
fn the_end_of_the_process_withdraws_requests_and_previews_and_ends_a_compaction() {
    let (session, _supervisor, _dir) = idle("opencode-answer-finish");
    on_event(&session.shared, &permission("per_1", OWN));
    let updates = session.shared.core.state().mapper.set_compacting(true);
    session.shared.core.apply(updates);
    session.shared.finish();
    assert_eq!(state_of(&session, "permission-per_1"), Some(RequestState::Withdrawn));
    assert_eq!(session.with_thread(Thread::activity), None);
}
