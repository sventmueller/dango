use std::time::UNIX_EPOCH;

use ide_thread::{Lane, Thread, ThreadId, ToolStatus};
use serde_json::json;

use super::*;

#[test]
fn a_turn_started_past_what_the_clock_holds_takes_the_time_it_was_read() {
    let at = UNIX_EPOCH + Duration::from_secs(9);
    let thread = json!({"id": "thr_1", "turns": [{"id": "turn-0", "startedAt": u64::MAX, "items": [
        {"type": "agentMessage", "id": "m0", "text": "Earlier answer"}]}]});
    let mut read = Thread::new(ThreadId::from("t"), crate::AGENT, "/w");
    read.apply_all(Mapper::new(7).history(&thread, at));
    assert_eq!(read.entries(&Lane::Main)[0].at, at);
}

fn errors(updates: &[Update]) -> Vec<(ErrorKind, String)> {
    updates
        .iter()
        .filter_map(|u| match u {
            Update::Put {
                entry: EntryKind::Notice(Notice::Error { kind, message }),
                ..
            } => Some((kind.clone(), message.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn errors_of_any_shape_map_to_a_notice() {
    let mut mapper = Mapper::new(1);
    let mut caps = Capabilities::default();
    let mut note = |method: &str, params: Value| mapper.notification(method, &params, &mut caps, UNIX_EPOCH).0;
    assert!(errors(&note("turn/completed", json!([{"status": "failed"}]))).is_empty());
    note("turn/started", json!({"turn": {"id": "u2"}}));
    let failed = note("turn/completed", json!({"turn": {"id": "u2", "status": "failed"}}));
    assert_eq!(errors(&failed), [(ErrorKind::Api, "failed".to_string())]);
    let info = note(
        "turn/completed",
        json!({"turn": {"status": "failed", "error": {"codexErrorInfo": {"contextWindowExceeded": null}}}}),
    );
    assert_eq!(errors(&info), [(ErrorKind::Turn, "failed".to_string())]);
    let full = note(
        "error",
        json!({"turnId": "u", "willRetry": false, "error": {"message": "Bad", "additionalDetails": "why",
            "codexErrorInfo": "unauthorized"}}),
    );
    assert_eq!(errors(&full), [(ErrorKind::Auth, "Bad\nwhy".to_string())]);
    let shapeless = note("error", json!({"error": "boom", "willRetry": "yes"}));
    assert_eq!(errors(&shapeless), [(ErrorKind::Api, String::new())]);
}

#[test]
fn a_stored_failed_turn_shows_an_error_unless_it_is_null() {
    let at = UNIX_EPOCH;
    let thread = |error: Value| json!({"turns": [{"id": "u", "status": "failed", "error": error}], "name": 3});
    assert_eq!(errors(&Mapper::new(1).history(&thread(json!("x")), at)).len(), 1);
    assert!(errors(&Mapper::new(1).history(&thread(Value::Null), at)).is_empty());
    assert!(
        !Mapper::new(1)
            .history(&thread(Value::Null), at)
            .iter()
            .any(|u| matches!(u, Update::Title(_)))
    );
}

#[test]
fn usage_that_is_there_as_null_still_reports_and_a_missing_one_does_not() {
    let mut mapper = Mapper::new(1);
    let mut caps = Capabilities::default();
    let (null, _) = mapper.notification(
        "thread/tokenUsage/updated",
        &json!({"tokenUsage": null}),
        &mut caps,
        UNIX_EPOCH,
    );
    assert!(matches!(null.as_slice(), [Update::Usage(p)] if p.input_tokens == Some(0)));
    let (missing, _) = mapper.notification("thread/tokenUsage/updated", &json!({}), &mut caps, UNIX_EPOCH);
    assert!(missing.is_empty());
}

#[test]
fn a_turn_that_runs_as_its_thread_is_resumed_goes_on() {
    let items = json!([
        {"type": "commandExecution", "id": "c1", "command": "ls", "status": "completed"},
        {"type": "commandExecution", "id": "c2", "command": "make", "status": "inProgress"},
        {"type": "agentMessage", "id": "m1", "text": "It bui"}]);
    let resumed = |status: &str, active: &str| {
        let thread = json!({"id": "thr", "status": {"type": active}, "turns": [
            {"id": "u1", "status": status, "items": items}]});
        let mut mapper = Mapper::new(7);
        mapper.set_thread("thr");
        let mut read = Thread::new(ThreadId::from("t"), crate::AGENT, "/w");
        read.apply_all(mapper.history(&thread, UNIX_EPOCH));
        (mapper, read)
    };
    let card = |thread: &Thread, item: &str| match &thread.entry_by_key(&item_key("u1", item)).unwrap().kind {
        EntryKind::ToolCall(call) => call.status.clone(),
        other => panic!("{other:?}"),
    };
    let streams = |thread: &Thread| {
        let entry = thread.entry_by_key(&item_key("u1", "m1")).unwrap();
        matches!(&entry.kind, EntryKind::AgentMessage(message) if message.streaming)
    };
    let (mut mapper, mut thread) = resumed("inProgress", "active");
    assert_eq!(mapper.turn(), Some("u1"));
    assert_eq!(card(&thread, "c1"), ToolStatus::Completed);
    assert_eq!(card(&thread, "c2"), ToolStatus::InProgress);
    assert!(streams(&thread));
    let mut caps = Capabilities::default();
    let mut note = |method: &str, params: Value| mapper.notification(method, &params, &mut caps, UNIX_EPOCH).0;
    thread.apply_all(note(
        "item/completed",
        json!({"threadId": "thr", "turnId": "u1", "item":
            {"type": "commandExecution", "id": "c2", "command": "make", "status": "failed"}}),
    ));
    thread.apply_all(note(
        "turn/completed",
        json!({"threadId": "thr", "turn": {"id": "u1", "status": "completed"}}),
    ));
    assert_eq!(card(&thread, "c2"), ToolStatus::Failed);
    assert!(!streams(&thread));
    assert_eq!(mapper.turn(), None);
    for (status, active) in [("inProgress", "idle"), ("completed", "active")] {
        let (mapper, thread) = resumed(status, active);
        assert_eq!(mapper.turn(), None, "{status} in a thread that is {active}");
        assert!(!streams(&thread) && card(&thread, "c2") == ToolStatus::Completed);
    }
}
