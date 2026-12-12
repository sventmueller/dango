use std::time::SystemTime;

use super::*;
use crate::{AgentMessage, Question, QuestionItem, ThreadId};

fn put(thread: &mut Thread, lane: Lane, key: &str) -> EntryId {
    let entry = EntryKind::AgentMessage(AgentMessage {
        markdown: key.into(),
        streaming: false,
    });
    let update = Update::Put {
        lane,
        key: Some(key.into()),
        at: SystemTime::now(),
        entry,
    };
    match thread.apply(update)[..] {
        [.., Change::Inserted { id, .. }] => id,
        _ => panic!("{key} was not inserted"),
    }
}

#[test]
fn a_repair_rebuilds_the_indexes_a_change_left_halfway() {
    let mut thread = Thread::new(ThreadId::from("t1"), "claude", "/work");
    put(&mut thread, Lane::Main, "first");
    let second = put(&mut thread, Lane::Main, "second");
    let aside = put(&mut thread, Lane::Subagent("helper".into()), "aside");
    thread.main.remove(0);
    thread.next = 1;
    thread.running = 3;

    thread.repair();

    assert_eq!(thread.place(second), Some((&Lane::Main, 0)));
    assert_eq!(thread.entry_by_key("second").map(|e| e.id), Some(second));
    assert!(
        thread.entry_by_key("first").is_none(),
        "a key of a removed entry is dropped"
    );
    assert_eq!(thread.place(aside), Some((&Lane::Subagent("helper".into()), 0)));
    assert_eq!(thread.running, 0);
    let later = put(&mut thread, Lane::Main, "later");
    assert!(later.0 > aside.0, "new entries take numbers no entry has");
}

#[test]
fn older_tool_calls_keep_only_the_start_of_their_output() {
    use crate::{ToolCall, ToolKind, ToolOutput, ToolStatus};

    let mut thread = Thread::new(ThreadId::from("t1"), "claude", "/work");
    let lines = |n: usize| (0..n).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
    let call = |key: &str, status: ToolStatus, view: ToolView| {
        let mut call = ToolCall::new(key, key, ToolKind::Other);
        call.status = status;
        call.view = view;
        call.output = Some(ToolOutput::Text(lines(300)));
        Update::Put {
            lane: Lane::Main,
            key: Some(key.into()),
            at: SystemTime::now(),
            entry: EntryKind::ToolCall(call),
        }
    };
    let report = ToolView::Agent {
        description: "look".into(),
        agent_type: None,
        prompt: "look around".into(),
        background: false,
    };
    thread.apply(call("read", ToolStatus::Completed, ToolView::Other));
    thread.apply(call("running", ToolStatus::InProgress, ToolView::Other));
    thread.apply(call("report", ToolStatus::Completed, report));
    for n in 3..KEPT_WHOLE {
        put(&mut thread, Lane::Main, &format!("m{n}"));
    }
    let output = |thread: &Thread, key: &str| match &thread.entry_by_key(key).unwrap().kind {
        EntryKind::ToolCall(call) => match &call.output {
            Some(ToolOutput::Text(text)) => (text.lines().count(), call.lines_left_out()),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    };
    assert_eq!(output(&thread, "read"), (300, 0), "the latest entries stay whole");
    let before = thread.clone();
    let read = thread.entry_by_key("read").unwrap().id;
    let changes = thread.apply(Update::Put {
        lane: Lane::Main,
        key: Some("aging".into()),
        at: SystemTime::now(),
        entry: EntryKind::Notice(crate::Notice::Interrupted),
    });
    assert!(
        matches!(changes[..], [Change::Inserted { index: KEPT_WHOLE, .. }, Change::Updated { lane: Lane::Main, id }] if id == read)
    );
    assert_eq!(
        output(&thread, "read"),
        (crate::model::OLD_OUTPUT_LINES, 300 - crate::model::OLD_OUTPUT_LINES)
    );
    assert_eq!(output(&before, "read"), (300, 0), "a snapshot keeps its own");

    let changes = thread.apply(Update::Put {
        lane: Lane::Main,
        key: Some("aging running".into()),
        at: SystemTime::now(),
        entry: EntryKind::Notice(crate::Notice::Interrupted),
    });
    assert_eq!(changes.len(), 1, "a call that runs stays as it is");
    assert_eq!(output(&thread, "running"), (300, 0));
    thread.apply(Update::Tool {
        key: "running".into(),
        patch: crate::ToolPatch {
            status: Some(ToolStatus::Completed),
            ..crate::ToolPatch::default()
        },
    });
    assert_eq!(
        output(&thread, "running").0,
        crate::model::OLD_OUTPUT_LINES,
        "until it ends"
    );

    put(&mut thread, Lane::Main, "aging report");
    assert_eq!(output(&thread, "report"), (300, 0), "a subagent's report stays whole");
}

fn asked(request_id: Option<&str>, items: Vec<QuestionItem>) -> EntryKind {
    EntryKind::Question(Question {
        request_id: request_id.map(Into::into),
        tool_call: "call".into(),
        items,
        state: RequestState::Pending,
    })
}

fn item(question: &str) -> QuestionItem {
    QuestionItem {
        header: None,
        question: question.into(),
        options: Vec::new(),
        multi_select: false,
    }
}

fn put_kind(key: &str, entry: EntryKind) -> Update {
    Update::Put {
        lane: Lane::Main,
        key: Some(key.into()),
        at: SystemTime::now(),
        entry,
    }
}

fn answered() -> Update {
    Update::Resolve {
        key: "call".into(),
        state: RequestState::Decided(Decision::Answered(Vec::new())),
    }
}

fn question(thread: &Thread) -> &Question {
    let EntryKind::Question(question) = &thread.entry_by_key("call").unwrap().kind else {
        panic!("a question")
    };
    question
}

#[test]
fn a_question_put_again_empty_keeps_its_answer_and_what_it_asked() {
    let mut thread = Thread::new(ThreadId::from("t1"), "claude", "/work");
    thread.apply(put_kind("call", asked(Some("r1"), vec![item("Which?")])));
    thread.apply(answered());
    thread.apply(put_kind("call", asked(None, Vec::new())));
    assert!(thread.pending_requests().is_empty(), "the answer stands");
    assert_eq!(question(&thread).items, [item("Which?")]);
    assert_eq!(question(&thread).request_id.as_deref(), Some("r1"));
    assert!(
        thread
            .apply(Update::Ask {
                key: "call".into(),
                request_id: "r1".into()
            })
            .is_empty(),
        "asked again"
    );
    assert!(thread.pending_requests().is_empty());
    thread.apply(Update::Ask {
        key: "call".into(),
        request_id: "r2".into(),
    });
    assert_eq!(thread.pending_requests().len(), 1, "another id is another question");
}

#[test]
fn a_request_put_again_with_another_id_waits_again() {
    let mut thread = Thread::new(ThreadId::from("t1"), "claude", "/work");
    thread.apply(put_kind("call", asked(Some("r1"), vec![item("Which?")])));
    thread.apply(answered());
    thread.apply(put_kind("call", asked(Some("r2"), vec![item("Which?")])));
    assert_eq!(thread.pending_requests().len(), 1);
}

#[test]
fn a_shown_question_waits_for_nothing_and_is_withdrawn_with_its_lane() {
    let mut thread = Thread::new(ThreadId::from("t1"), "claude", "/work");
    thread.apply(put_kind("call", asked(None, vec![item("Which?")])));
    thread.apply(Update::Put {
        lane: Lane::Subagent("sub".into()),
        key: Some("sub-call".into()),
        at: SystemTime::now(),
        entry: asked(None, vec![item("Where?")]),
    });
    thread.apply(put_kind("asked", asked(Some("r"), vec![item("When?")])));
    assert_eq!(thread.pending_requests().len(), 1, "only the asked one waits");
    assert!(thread.entry_by_key("call").unwrap().kind.is_preview());
    let changes = thread.apply(Update::WithdrawPreviews { lane: Some(Lane::Main) });
    assert_eq!(changes.len(), 1, "only the main lane's preview");
    assert_eq!(question(&thread).state, RequestState::Withdrawn);
    assert_eq!(
        thread.apply(Update::WithdrawPreviews { lane: None }).len(),
        1,
        "then the subagent's"
    );
    assert_eq!(thread.pending_requests().len(), 1, "an asked question stays");
}

#[test]
fn a_permission_put_again_keeps_its_decision_unless_it_is_another_request() {
    let mut thread = Thread::new(ThreadId::from("t1"), "claude", "/work");
    let request = |id: &str| {
        EntryKind::PermissionRequest(crate::PermissionRequest {
            request_id: id.into(),
            tool_call: None,
            tool_name: "Bash".into(),
            title: None,
            description: None,
            reason: None,
            blocked_path: None,
            input: serde_json::json!({"command": "ls"}),
            options: Vec::new(),
            default_to_no: false,
            state: RequestState::Pending,
        })
    };
    thread.apply(put_kind("call", request("p1")));
    thread.apply(Update::Resolve {
        key: "call".into(),
        state: RequestState::Decided(Decision::Denied { message: None }),
    });
    thread.apply(put_kind("call", request("p1")));
    assert!(thread.pending_requests().is_empty(), "the same request stays decided");
    thread.apply(put_kind("call", request("p2")));
    assert_eq!(thread.pending_requests().len(), 1);
}

#[test]
fn a_compaction_outside_a_turn_is_work() {
    let mut thread = Thread::new(ThreadId::from("t1"), "claude", "/work");
    assert!(!thread.busy());
    thread.apply(Update::Activity(Some(crate::Activity::Compacting)));
    assert!(thread.busy());
    thread.apply(Update::Activity(Some(crate::Activity::Requesting)));
    assert!(!thread.busy(), "a request alone is no work");
}

#[test]
fn a_thread_its_changes_and_capabilities_cross_json_unchanged() {
    use crate::{Attachment, Capabilities, UserMessage};

    let mut thread = Thread::new(ThreadId::from("t1"), "claude", "/work");
    let message = UserMessage {
        text: "look at this".into(),
        attachments: vec![Attachment::Image {
            name: Some("shot.png".into()),
            media_type: "image/png".into(),
            data: Arc::from(&b"\x89PNG"[..]),
        }],
        message_id: Some("m1".into()),
    };
    let mut changes = thread.apply(Update::Put {
        lane: Lane::Main,
        key: Some("m1".into()),
        at: SystemTime::now(),
        entry: EntryKind::UserMessage(message),
    });
    put(&mut thread, Lane::Main, "answer");
    let aside = put(&mut thread, Lane::Subagent("helper".into()), "aside");
    changes.push(Change::Header(Field::Title));

    let copy: Thread = serde_json::from_str(&serde_json::to_string(&thread).unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(&copy).unwrap(),
        serde_json::to_value(&thread).unwrap()
    );
    assert_eq!(copy.entries(&Lane::Main), thread.entries(&Lane::Main));
    assert_eq!(copy.entry_by_key("answer"), thread.entry_by_key("answer"));
    assert_eq!(
        copy.place(aside),
        Some((&Lane::Subagent("helper".into()), 0)),
        "the lookup indexes cross with the entries"
    );
    let back: Vec<Change> = serde_json::from_str(&serde_json::to_string(&changes).unwrap()).unwrap();
    assert_eq!(back, changes);
    let offered = Capabilities {
        images: true,
        agent: Some(("gemini".into(), None, "1.0".into())),
        ..Capabilities::default()
    };
    let back: Capabilities = serde_json::from_value(serde_json::to_value(&offered).unwrap()).unwrap();
    assert_eq!(back, offered);
}

#[test]
fn a_copy_that_takes_the_patches_matches_the_thread() {
    let mut thread = Thread::new(ThreadId::from("t1"), "claude", "/work");
    put(&mut thread, Lane::Main, "first");
    let mut copy = thread.clone();
    let mut changes = Vec::new();
    changes.extend(thread.apply(Update::Append {
        key: "first".into(),
        text: " more".into(),
    }));
    put(&mut thread, Lane::Subagent("helper".into()), "aside");
    changes.push(Change::Inserted {
        lane: Lane::Subagent("helper".into()),
        id: thread.entry_by_key("aside").map(|e| e.id).unwrap(),
        index: 0,
    });
    let second = put(&mut thread, Lane::Main, "second");
    changes.push(Change::Inserted {
        lane: Lane::Main,
        id: second,
        index: 1,
    });
    changes.extend(thread.apply(Update::Remove { key: "first".into() }));

    let patch = thread.patch(&changes).expect("no clearing");
    let text = serde_json::to_string(&patch).unwrap();
    copy.apply_patch(serde_json::from_str(&text).unwrap());

    let entries = |t: &Thread, lane: &Lane| t.entries(lane).iter().map(|e| (**e).clone()).collect::<Vec<_>>();
    assert_eq!(entries(&copy, &Lane::Main), entries(&thread, &Lane::Main));
    let helper = Lane::Subagent("helper".into());
    assert_eq!(entries(&copy, &helper), entries(&thread, &helper));
    assert_eq!(copy.entry_by_key("second").map(|e| e.id), Some(second));
    assert_eq!(copy.place(second), thread.place(second));
    assert!(thread.patch(&[Change::Cleared]).is_none());
}
