use std::time::UNIX_EPOCH;

use ide_thread::{Lane, Thread, ThreadId};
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
