use serde_json::json;

use crate::{
    AgentMessage, Attachment, Change, EntryKind, Field, InfoLevel, Lane, Notice, PermissionOption, RequestState,
    Status, Thought, Thread, ThreadId, ToolOutput, ToolView, Update, known_changes,
};

const NEWER: &str = r#"{"hologram":{"depth":3,"lines":["a","é"],"at":1.5}}"#;

#[test]
fn a_kind_this_version_does_not_know_is_kept_and_written_as_it_came() {
    for came in [
        NEWER,
        r#""hologram""#,
        r#"{"hologram":null}"#,
        r#"{"hologram":[],"more":1}"#,
    ] {
        let EntryKind::Unknown(unknown) = serde_json::from_str(came).unwrap() else {
            panic!("{came} is no kind of this version");
        };
        assert_eq!(unknown.kind(), "hologram");
        assert_eq!(serde_json::to_string(&EntryKind::Unknown(unknown)).unwrap(), came);
    }
    let value: serde_json::Value = serde_json::from_str(NEWER).unwrap();
    let read: EntryKind = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(
        serde_json::to_value(read).unwrap(),
        value,
        "also from a value already read"
    );
}

#[test]
fn a_kind_this_version_knows_reads_as_before_and_is_kept_with_a_content_it_does_not() {
    let message = EntryKind::AgentMessage(AgentMessage {
        markdown: "hello".into(),
        streaming: true,
    });
    let text = serde_json::to_string(&message).unwrap();
    assert_eq!(text, r#"{"agent_message":{"markdown":"hello","streaming":true}}"#);
    assert_eq!(serde_json::from_str::<EntryKind>(&text).unwrap(), message);
    let newer = r#"{"agent_message":{"markdown":7}}"#;
    let kept: EntryKind = serde_json::from_str(newer).unwrap();
    assert!(matches!(kept, EntryKind::Unknown(_)));
    assert_eq!(serde_json::to_string(&kept).unwrap(), newer);
    for broken in ["{}", "7", "[]"] {
        assert!(serde_json::from_str::<EntryKind>(broken).is_err(), "{broken}");
    }
}

#[test]
fn notices_of_every_shape_read_back_and_an_unknown_one_stays_a_notice() {
    for notice in [
        Notice::Interrupted,
        Notice::Info {
            level: InfoLevel::Warning,
            text: "x".into(),
        },
        Notice::Stopped { reason: "y".into() },
    ] {
        let text = serde_json::to_string(&EntryKind::Notice(notice.clone())).unwrap();
        assert_eq!(
            serde_json::from_str::<EntryKind>(&text).unwrap(),
            EntryKind::Notice(notice)
        );
    }
    let newer = format!(r#"{{"notice":{NEWER}}}"#);
    let read: EntryKind = serde_json::from_str(&newer).unwrap();
    assert!(
        matches!(&read, EntryKind::Notice(Notice::Unknown(unknown)) if unknown.kind() == "hologram"),
        "{read:?}"
    );
    assert_eq!(serde_json::to_string(&read).unwrap(), newer);
}

#[test]
fn a_thread_with_an_unknown_entry_reads_whole_and_the_entry_waits_for_nothing() {
    let mut thread = Thread::new(ThreadId::from("t"), "claude", "/w");
    let thought = EntryKind::Thought(Thought::default());
    for (key, entry) in [("before", thought.clone()), ("newer", EntryKind::Todos(Vec::new()))] {
        thread.apply(Update::Put {
            lane: Lane::Main,
            key: Some(key.into()),
            at: std::time::UNIX_EPOCH,
            entry,
        });
    }
    let stored = serde_json::to_string(&thread).unwrap();
    let newer = stored.replace(r#"{"todos":[]}"#, NEWER);
    assert_ne!(newer, stored);
    let read: Thread = serde_json::from_str(&newer).unwrap();
    assert_eq!(read.entry_by_key("before").unwrap().kind, thought);
    let unknown = &read.entry_by_key("newer").unwrap().kind;
    assert!(matches!(unknown, EntryKind::Unknown(_)));
    assert!(!unknown.waits_for_answer() && !unknown.is_preview());
    assert!(read.pending_requests().is_empty() && read.status() == Status::Idle);
    let again: Thread = serde_json::from_str(&serde_json::to_string(&read).unwrap()).unwrap();
    assert_eq!(&again.entry_by_key("newer").unwrap().kind, unknown);
    assert!(
        serde_json::to_string(&again).unwrap().contains(NEWER),
        "stored as it came"
    );
}

#[test]
fn a_change_this_version_cannot_read_means_everything_changed() {
    let read = |text: &str| known_changes(&mut serde_json::Deserializer::from_str(text)).unwrap();
    assert_eq!(
        read(r#"["usage",{"header":"title"}]"#),
        [Change::Usage, Change::Header(Field::Title)]
    );
    for newer in [
        json!(["usage", {"folded": {"lane": "main"}}]),
        json!([{"header": "mood"}, "usage"]),
    ] {
        assert_eq!(read(&newer.to_string()), [Change::Cleared], "{newer}");
    }
}

#[test]
fn an_unknown_value_beside_the_entries_leaves_the_thread_readable() {
    let mut thread = Thread::new(ThreadId::from("t1"), "claude", "/w");
    thread.apply(Update::Todos(vec![crate::Todo {
        content: "x".into(),
        active_form: None,
        status: crate::TodoStatus::Pending,
    }]));
    let mut json = serde_json::to_value(&thread).unwrap();
    json["status"] = json!("dreaming");
    json["activity"] = json!({"humming": 1});
    json["todos"][0]["status"] = json!("postponed");
    json["rate_limits"] = json!([{"window": "w", "status": "elastic", "utilization": null, "resets_at_ms": null}]);
    json["background"] = json!([{
        "task": "b", "kind": {"rocket": 3}, "label": "l", "status": "orbiting", "started_ms": null, "ended_ms": null,
        "tool_call": null, "parent": null, "backgrounded": true, "ambient": false,
        "output": {"path": null, "text": null, "total_bytes": null, "truncated": false},
    }]);
    json["more"] = json!(1);
    let read: Thread = serde_json::from_str(&json.to_string()).unwrap();
    assert_eq!(read.status(), Status::Running, "never taken for an agent at rest");
    assert_eq!(
        (read.activity(), read.todos().len(), read.rate_limits().len()),
        (None, 1, 1),
        "an item in a state of its own is still an item"
    );
    let [item] = read.background() else {
        panic!("the item is still there")
    };
    assert_eq!((item.id.as_str(), item.status), ("b", crate::TaskStatus::Running));
}

#[test]
fn a_patch_with_unknown_parts_changes_what_can_be_read() {
    let mut thread = Thread::new(ThreadId::from("t1"), "claude", "/w");
    let mut copy = thread.clone();
    let changes = thread.apply_all([
        Update::Todos(Vec::new()),
        Update::Status(Status::Running),
        Update::Title("new".into()),
    ]);
    let mut json = serde_json::to_value(thread.patch(&changes).unwrap()).unwrap();
    json["head"]["status"] = json!("dreaming");
    json["todos"] = json!([{"content": "x", "status": "postponed"}]);
    json["more"] = json!({"a": 1});
    let patch = serde_json::from_str(&json.to_string()).unwrap();
    assert!(copy.apply_patch(patch));
    assert_eq!((copy.title(), copy.status()), ("new", Status::Running));
}

/// `value` read and written again, which is as it came.
fn kept(value: serde_json::Value) -> EntryKind {
    let read: EntryKind = serde_json::from_str(&value.to_string()).unwrap();
    assert!(
        !matches!(read, EntryKind::Unknown(_)),
        "{value} is an entry this version shows"
    );
    assert_eq!(serde_json::to_value(&read).unwrap(), value, "stored as it came");
    read
}

fn permission(options: serde_json::Value, state: serde_json::Value) -> EntryKind {
    kept(json!({"permission_request": {
        "request": "r1", "tool_call": null, "tool_name": "Bash", "title": null, "description": null, "reason": null,
        "blocked_path": null, "input": {}, "options": options, "default_to_no": false, "state": state,
    }}))
}

#[test]
fn an_unknown_option_keeps_its_place_and_the_request_can_be_answered() {
    let newer = json!(["allow_once", {"allow_for": {"minutes": 5}}, "deny"]);
    let entry = permission(newer, json!("pending"));
    assert!(entry.waits_for_answer());
    let EntryKind::PermissionRequest(request) = entry else {
        panic!("a request")
    };
    assert_eq!(
        request.options[2],
        PermissionOption::Deny,
        "an answer names its option by its place"
    );
    assert!(matches!(&request.options[1], PermissionOption::Unknown(option) if option.kind() == "allow_for"));
    let scope = json!([{"allow_always": {"suggestion": 0, "rule": "ls", "scope": "team"}}]);
    let EntryKind::PermissionRequest(request) = permission(scope, json!("pending")) else {
        panic!("a request")
    };
    assert!(matches!(request.options[0], PermissionOption::AllowAlways { .. }));
}

#[test]
fn a_request_in_an_unknown_state_is_not_answered_again() {
    for state in [json!("escalated"), json!({"decided": {"delegated": {"to": "lead"}}})] {
        assert!(!permission(json!(["allow_once"]), state).waits_for_answer());
    }
    let EntryKind::PermissionRequest(request) = permission(json!([]), json!("escalated")) else {
        panic!("a request")
    };
    assert!(matches!(request.state, RequestState::Unknown(_)));
}

#[test]
fn a_tool_call_with_unknown_parts_keeps_what_it_can_show() {
    let entry = kept(json!({"tool_call": {
        "tool_call": "c", "name": "Scan", "kind": "measure", "title": "Scan", "status": "cooling", "input": {"a": 1},
        "view": {"volume": {"depth": 3}}, "output": {"mesh": []}, "started_ms": 5, "ended_ms": null, "elapsed_ms": 7,
        "parent": null, "summary": null, "background_task": null, "lines_left_out": 0,
        "changes_left_out": {"added": 0, "removed": 0},
    }}));
    let EntryKind::ToolCall(mut call) = entry else {
        panic!("a tool call")
    };
    assert!(matches!(
        (&call.view, &call.output),
        (ToolView::Unknown(_), Some(ToolOutput::Unknown(_)))
    ));
    assert!(!call.has_ended());
    call.status = crate::ToolStatus::Completed;
    call.settle();
    assert_eq!(call.input, json!({"a": 1}), "the raw input stands for the view");
}

#[test]
fn an_unknown_attachment_leaves_the_message_readable() {
    let entry = kept(json!({"user_message": {
        "text": "look", "attachments": [{"recording": {"seconds": 4}}, {"file": {"path": "/a", "lines": null}}],
        "message": null,
    }}));
    let EntryKind::UserMessage(message) = entry else {
        panic!("a message")
    };
    assert_eq!(message.text, "look");
    assert!(matches!(
        message.attachments[..],
        [Attachment::Unknown(_), Attachment::File { .. }]
    ));
}

#[test]
fn notices_with_unknown_parts_still_read() {
    kept(json!({"notice": {"error": {"kind": "quota", "message": "m"}}}));
    kept(json!({"notice": {"info": {"level": "cheer", "text": "t"}}}));
    kept(json!({"notice": {"hook": {
        "id": "h", "name": "n", "event": "e", "output": "", "exit_code": null, "outcome": "deferred",
    }}}));
    kept(json!({"notice": {"rate_limit": {
        "window": "five_hour", "status": "elastic", "utilization": 0.5, "resets_at_ms": 5,
    }}}));
    kept(json!({"todos": [{"content": "c", "active_form": null, "status": "parked"}]}));
}

#[test]
fn a_thread_as_older_versions_stored_it_still_reads() {
    let time = json!({"secs_since_epoch": 5, "nanos_since_epoch": 250_000_999});
    let took = json!({"secs": 1, "nanos": 500_000_000});
    let older = json!({
        "id": "t1", "title": "", "agent": "claude", "cwd": "/w", "session": null, "status": "idle", "activity": null,
        "mode": null, "model": null, "effort": null, "rate_limits": [], "todos": [],
        "usage": {
            "input_tokens": 0, "output_tokens": 0, "cache_read_tokens": 0, "cache_write_tokens": 0, "cost_usd": null,
            "reported_cost": null, "reported_tokens": null, "context_used": null, "context_size": null,
            "turns": [{"message": 1, "cost_usd": null, "tokens": null, "duration": took}], "models": [],
            "breakdown": null, "subscription": false,
        },
        "main": [
            {"id": 1, "at": time, "uuid": null, "follows": null, "kind": {"user_message": {
                "text": "x", "message_id": null,
                "attachments": [{"selection": {"path": "/a", "lines": [2, 4], "text": "y"}}],
            }}},
            {"id": 2, "at": time, "uuid": null, "follows": null, "kind": {"question": {
                "request_id": "r1", "tool_call": "c", "items": [], "state": "withdrawn",
            }}},
        ],
        "subagents": [{
            "key": "s", "task_id": "k", "agent_type": null, "description": "", "status": "completed", "started": time,
            "ended": time, "elapsed": took, "tokens": 0, "tool_uses": 0, "last_tool": null, "summary": null,
            "cancellable": false, "backgrounded": false, "parent": null,
        }],
        "lanes": {"s": []}, "background": [], "running": 0, "next": 9, "keys": {"m": 1},
        "places": {"1": ["main", 0], "2": ["main", 1]},
    });
    let read: Thread = serde_json::from_str(&older.to_string()).unwrap();
    assert_eq!(
        (read.cwd(), read.entries(&Lane::Main).len()),
        (std::path::Path::new("/w"), 2)
    );
    let second = read.entries(&Lane::Main)[1].id;
    assert_eq!(read.place(second), Some((&Lane::Main, 1)));
    let named = read.entry_by_key("m").expect("the key of the index is the entry's");
    assert_eq!((named.id.get(), named.key.as_deref()), (1, Some("m")));
    let mut goes_on = read.clone();
    let todos = EntryKind::Todos(Vec::new());
    goes_on.apply(Update::Put {
        lane: Lane::Main,
        key: None,
        at: std::time::UNIX_EPOCH,
        entry: todos,
    });
    assert_eq!(goes_on.entries(&Lane::Main)[2].id.get(), 9, "no number comes back");
    let written = serde_json::to_value(&read).unwrap();
    assert_eq!(written["folder"], json!("/w"));
    assert_eq!(written["main"][0]["at_ms"], json!(5250));
    assert_eq!(written["usage"]["turns"][0]["duration_ms"], json!(1500));
    assert_eq!(written["subagents"][0]["task"], json!("k"));
    let lines = &written["main"][0]["kind"]["user_message"]["attachments"][0]["selection"]["lines"];
    assert_eq!(lines, &json!({"first": 2, "last": 4}));
    assert_eq!(written["main"][1]["kind"]["question"]["request"], json!("r1"));
}
