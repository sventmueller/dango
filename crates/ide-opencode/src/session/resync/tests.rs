use ide_agent_core::testing::message;
use ide_thread::{RequestState, Thread};
use serde_json::json;

use super::super::children::{self, Origin};
use super::super::events::on_event;
use super::super::stub::{OWN, entry, idle};
use super::super::turns::{Sent, begin, turn_after};
use super::*;

fn event(kind: &str, data: Value) -> Value {
    let mut data = data;
    data["sessionID"] = json!(OWN);
    json!({"type": kind, "data": data})
}

fn asks(id: &str) -> Value {
    json!({"id": id, "sessionID": OWN, "action": "shell", "resources": ["ls"]})
}

fn busy() -> Value {
    json!({"id": OWN, "time": {"busy": 2, "idle": 1}})
}

fn rests() -> Value {
    json!({"id": OWN, "time": {"busy": 1, "idle": 2}})
}

fn answers(info: Value, messages: Value) -> Answers {
    Answers {
        info,
        messages: serde_json::from_value(messages).unwrap(),
        waiting: Vec::new(),
    }
}

/// Lets the server answer the reading `number`; what is left to do.
fn take(session: &Session, number: u64, answers: Answers) -> Next {
    let core = &session.shared.core;
    core.change(|state| state.take_answers(number, OWN, answers))
}

fn begin_reading(session: &Session) -> u64 {
    session.shared.core.state().begin_reading()
}

fn status(session: &Session) -> Status {
    session.with_thread(Thread::status)
}

/// Sends a message as far as the request that goes out; its key.
fn sends(session: &Session) -> String {
    session.shared.core.change(|state| {
        let (key, updates) = begin(state, &message("go"));
        state.prompts.hand(&key);
        (updates, key)
    })
}

#[test]
fn an_end_told_while_the_server_is_asked_stays_and_its_words_too() {
    let (session, _supervisor, _dir) = idle("opencode-resync-end");
    let shared = &session.shared;
    on_event(shared, &event("session.execution.started", json!({})));
    let number = begin_reading(&session);
    let said = json!({"assistantMessageID": "m", "ordinal": 0, "text": "Done."});
    on_event(shared, &event("session.text.ended", said));
    on_event(shared, &event("session.execution.succeeded", json!({})));
    take(&session, number, answers(busy(), json!([])));
    assert_eq!(status(&session), Status::Idle);
    assert!(shared.core.state().mapper.turn.is_idle());
    let text = entry(&session, "text:m:0");
    assert!(matches!(text, Some(EntryKind::AgentMessage(m)) if m.markdown == "Done."));
}

#[test]
fn a_turn_whose_end_the_gap_swallowed_ends_and_one_that_began_since_runs() {
    let (session, _supervisor, _dir) = idle("opencode-resync-swallowed");
    let shared = &session.shared;
    on_event(shared, &event("session.execution.started", json!({})));
    let number = begin_reading(&session);
    take(&session, number, answers(rests(), json!([])));
    assert_eq!(status(&session), Status::Idle);
    let number = begin_reading(&session);
    on_event(shared, &event("session.execution.started", json!({})));
    take(&session, number, answers(rests(), json!([])));
    assert_eq!(status(&session), Status::Running);
}

#[test]
fn a_message_on_its_way_stays_and_its_turn_waits_until_the_server_worked_on_it() {
    let (session, _supervisor, _dir) = idle("opencode-resync-message");
    let shared = &session.shared;
    let key = sends(&session);
    let number = begin_reading(&session);
    take(&session, number, answers(rests(), json!([])));
    assert!(entry(&session, &key).is_some(), "the user still sees it");
    assert_eq!(status(&session), Status::Running);
    turn_after(Sent::Start, key.clone())(&Ok(json!({"data": {"id": "msg_1"}})), shared);
    let number = begin_reading(&session);
    let user = json!({"id": "msg_1", "type": "user", "text": "go"});
    take(&session, number, answers(rests(), json!([user])));
    assert_eq!(status(&session), Status::Running, "the server has not begun");
    let number = begin_reading(&session);
    let over = json!([user, {"id": "i", "type": "idle", "outcome": "succeeded"}]);
    take(&session, number, answers(rests(), over));
    assert_eq!(status(&session), Status::Idle);
}

#[test]
fn a_message_the_answers_show_already_shows_once() {
    let (session, _supervisor, _dir) = idle("opencode-resync-once");
    let key = sends(&session);
    let number = begin_reading(&session);
    let user = json!([{"id": "msg_1", "type": "user", "text": "go"}]);
    take(&session, number, answers(busy(), user));
    turn_after(Sent::Start, key)(&Ok(json!({"data": {"id": "msg_1"}})), &session.shared);
    let users = session.with_thread(|thread| {
        let entries = thread.entries(&Lane::Main).iter();
        entries.filter(|e| matches!(e.kind, EntryKind::UserMessage(_))).count()
    });
    assert_eq!(users, 1);
}

#[test]
fn requests_asked_and_settled_meanwhile_are_as_the_stream_told() {
    let (session, _supervisor, _dir) = idle("opencode-resync-asks");
    let shared = &session.shared;
    on_event(shared, &event("permission.asked", asks("per_old")));
    on_event(shared, &event("permission.asked", asks("per_kept")));
    let number = begin_reading(&session);
    let answered = json!({"requestID": "per_old", "reply": "once"});
    on_event(shared, &event("permission.replied", answered));
    on_event(shared, &event("permission.asked", asks("per_new")));
    let mut read = answers(busy(), json!([]));
    read.waiting = ["per_old", "per_kept", "per_missed"]
        .map(|id| Waiting::new(&asks(id), false, Ok(Origin::Own)))
        .into();
    take(&session, number, read);
    let waits = |id: &str| {
        let shown = match entry(&session, &format!("permission-{id}")) {
            Some(EntryKind::PermissionRequest(asked)) => asked.state == RequestState::Pending,
            _ => false,
        };
        assert_eq!(shown, shared.core.state().asks.contains(id), "{id}: card and request");
        shown
    };
    assert!(!waits("per_old"));
    assert!(waits("per_kept") && waits("per_new") && waits("per_missed"));
    assert_eq!(status(&session), Status::RequiresAction);
}

#[test]
fn a_message_answered_after_the_server_was_asked_stays_in_the_thread() {
    let (session, _supervisor, _dir) = idle("opencode-resync-answered");
    let key = sends(&session);
    let number = begin_reading(&session);
    turn_after(Sent::Start, key.clone())(&Ok(json!({"data": {"id": "msg_1"}})), &session.shared);
    take(&session, number, answers(rests(), json!([])));
    assert!(
        entry(&session, &key).is_some(),
        "the answers are older than the message"
    );
    assert_eq!(status(&session), Status::Running);
}

#[test]
fn a_turn_read_as_over_before_its_message_s_answer_came_ends_with_the_answer() {
    let (session, _supervisor, _dir) = idle("opencode-resync-late-answer");
    let key = sends(&session);
    let number = begin_reading(&session);
    let over = json!([{"id": "msg_1", "type": "user", "text": "go"}, {"id": "i", "type": "idle"}]);
    take(&session, number, answers(rests(), over));
    assert_eq!(
        status(&session),
        Status::Running,
        "nobody can say whose message that is"
    );
    turn_after(Sent::Start, key)(&Ok(json!({"data": {"id": "msg_1"}})), &session.shared);
    assert_eq!(status(&session), Status::Idle);
}

#[test]
fn an_end_nobody_can_place_has_the_server_asked_once_more() {
    let (session, _supervisor, _dir) = idle("opencode-resync-unsure");
    let key = sends(&session);
    let number = begin_reading(&session);
    on_event(&session.shared, &event("session.execution.succeeded", json!({})));
    assert_eq!(status(&session), Status::Running, "it may be an older turn's");
    turn_after(Sent::Start, key)(&Ok(json!({"data": {"id": "msg_1"}})), &session.shared);
    let user = json!({"id": "msg_1", "type": "user", "text": "go"});
    assert!(take(&session, number, answers(busy(), json!([user]))).again);
    let number = begin_reading(&session);
    let over = json!([user, {"id": "i", "type": "idle", "outcome": "succeeded"}]);
    assert!(!take(&session, number, answers(rests(), over)).again);
    assert_eq!(status(&session), Status::Idle);
}

#[test]
fn a_request_outside_the_session_s_turn_leaves_the_thread_at_rest_once_it_is_settled() {
    let (session, _supervisor, _dir) = idle("opencode-settled-idle");
    let shared = &session.shared;
    for settle in ["answered", "stopped"] {
        on_event(shared, &event("permission.asked", asks(settle)));
        assert_eq!(status(&session), Status::RequiresAction);
        match settle {
            "answered" => {
                let answered = json!({"requestID": settle, "reply": "once"});
                on_event(shared, &event("permission.replied", answered));
            }
            _ => ide_agent_core::AgentSession::cancel(&session),
        }
        assert_eq!(status(&session), Status::Idle, "{settle}");
    }
}

#[test]
fn a_later_reading_takes_the_place_of_an_earlier_one() {
    let (session, _supervisor, _dir) = idle("opencode-resync-twice");
    on_event(&session.shared, &event("session.execution.started", json!({})));
    let first = begin_reading(&session);
    let second = begin_reading(&session);
    take(&session, first, answers(rests(), json!([])));
    assert_eq!(status(&session), Status::Running, "the first changes nothing");
    take(&session, second, answers(rests(), json!([])));
    assert_eq!(status(&session), Status::Idle);
}

#[test]
fn a_stop_that_waited_for_the_beginning_goes_out_once_the_answers_tell_of_it() {
    let (session, _supervisor, _dir) = idle("opencode-resync-stop");
    let key = sends(&session);
    session.shared.core.state().mapper.turn.stop_once_begun();
    let number = begin_reading(&session);
    assert!(take(&session, number, answers(busy(), json!([]))).stop);
    assert!(!session.shared.core.state().mapper.turn.answered(&key, ()));
}

#[test]
fn a_request_nobody_can_place_is_shown_with_the_reason_and_not_after_it_was_settled() {
    let (session, _supervisor, _dir) = idle("opencode-unplaced");
    let shared = &session.shared;
    let data = json!({"id": "per_1", "sessionID": "ses_child", "action": "shell", "resources": ["ls"]});
    let failed = children::place(shared, "ses_child", &[std::time::Duration::ZERO]);
    assert!(failed.is_err(), "there is no server to ask");
    let asked = Waiting::new(&data, false, failed);
    let unplaced = || (shared.core.state().unplaced).insert("per_1".into(), "ses_child".into());
    unplaced();
    let settled = json!({"requestID": "per_1", "reply": "once"});
    on_event(shared, &event("permission.replied", settled));
    super::super::events::placed(shared, &asked);
    assert!(entry(&session, "permission-per_1").is_none());
    unplaced();
    super::super::events::placed(shared, &asked);
    assert!(entry(&session, "permission-per_1").is_some());
    let offer = shared.core.state().asks.get("per_1").cloned().unwrap();
    assert_eq!(offer.session.as_deref(), Some("ses_child"), "the answer goes there");
    let told = session.with_thread(|thread| format!("{:?}", thread.entries(&Lane::Main)));
    assert!(told.contains("Zu welchem Subagenten"), "{told}");
}
