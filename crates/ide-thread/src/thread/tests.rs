use std::time::SystemTime;

use super::*;
use crate::{AgentMessage, ThreadId};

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
