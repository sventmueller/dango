use std::time::{Duration, UNIX_EPOCH};

use ide_thread::{PermissionRequest, RequestState, SubagentPatch, ThreadId, ToolCall, ToolKind, Update};

use super::*;

fn sub(status: TaskStatus) -> Subagent {
    let mut thread = Thread::new(ThreadId::from("t"), "test", "/tmp");
    thread.apply(Update::Subagent(SubagentPatch {
        status: Some(status),
        ..SubagentPatch::new("call", UNIX_EPOCH)
    }));
    thread.subagents()[0].clone()
}

fn put(thread: &mut Thread, lane: Lane, entry: EntryKind) {
    thread.apply(Update::Put {
        lane,
        key: None,
        at: UNIX_EPOCH,
        entry,
    });
}

fn ask(id: &str, state: RequestState) -> EntryKind {
    EntryKind::PermissionRequest(PermissionRequest {
        request_id: id.into(),
        tool_call: None,
        tool_name: "Bash".into(),
        title: None,
        description: None,
        reason: None,
        blocked_path: None,
        input: serde_json::Value::Null,
        options: Vec::new(),
        default_to_no: false,
        state,
        answered_by: None,
    })
}

fn agent_call(id: &str) -> EntryKind {
    let mut call = ToolCall::new(id, "Task", ToolKind::Other);
    call.view = ToolView::Agent {
        description: "look".into(),
        agent_type: None,
        prompt: String::new(),
        background: false,
    };
    EntryKind::ToolCall(call)
}

fn ids(entries: &[&Entry]) -> Vec<String> {
    entries
        .iter()
        .filter_map(|e| match &e.kind {
            EntryKind::PermissionRequest(r) => Some(r.request_id.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn only_a_running_subagent_with_a_task_that_may_stop_offers_stopping() {
    let mut running = sub(TaskStatus::Running);
    assert!(!stoppable(&running), "no task id yet");
    running.task_id = Some("task".into());
    assert!(!stoppable(&running), "not cancellable");
    running.cancellable = true;
    assert!(stoppable(&running));
    running.status = TaskStatus::Completed;
    assert!(!stoppable(&running));
}

#[test]
fn a_running_subagent_counts_on_from_its_start_and_an_ended_one_keeps_its_report() {
    let mut running = sub(TaskStatus::Running);
    running.elapsed = Duration::from_secs(5);
    assert_eq!(running_time(&running, Duration::from_secs(9)), Duration::from_secs(9));
    assert_eq!(running_time(&running, Duration::from_secs(2)), Duration::from_secs(5));
    running.status = TaskStatus::Stopped;
    assert_eq!(running_time(&running, Duration::from_secs(9)), Duration::from_secs(5));
}

#[test]
fn the_progress_summary_shows_only_while_the_subagent_runs() {
    let mut running = sub(TaskStatus::Running);
    running.summary = Some("reading".into());
    assert_eq!(progress(&running), Some("reading"));
    running.status = TaskStatus::Completed;
    assert_eq!(progress(&running), None);
}

#[test]
fn an_ended_subagent_reports_its_summary_before_the_tool_output() {
    let mut done = sub(TaskStatus::Completed);
    done.summary = Some("summary".into());
    assert_eq!(
        report(Some(&done), || Some("output".into())).as_deref(),
        Some("summary")
    );
    let running = Subagent {
        summary: Some("busy".into()),
        ..sub(TaskStatus::Running)
    };
    assert_eq!(
        report(Some(&running), || Some("output".into())).as_deref(),
        Some("output")
    );
    assert_eq!(report(None, || None), None);
}

#[test]
fn the_report_drops_the_frame_the_cli_puts_around_it_for_the_model() {
    let output = "Agent finished. The report follows:\n  Found it.\nagentId: abc <usage>tokens</usage>";
    assert_eq!(report_of(output), "Found it.");
    assert_eq!(report_of("Plain answer\n<usage>1</usage>"), "Plain answer");
    assert_eq!(report_of("  just text  "), "just text");
}

#[test]
fn an_open_card_leaves_out_all_but_the_latest_entries() {
    assert_eq!(skipped(3), 0);
    assert_eq!(skipped(SHOWN_ENTRIES), 0);
    assert_eq!(skipped(SHOWN_ENTRIES + 5), 5);
}

#[test]
fn a_folded_card_gathers_the_waiting_requests_of_nested_subagents_in_order() {
    let mut thread = Thread::new(ThreadId::from("t"), "test", "/tmp");
    let outer = Lane::Subagent("outer".into());
    let inner = Lane::Subagent("inner".into());
    put(&mut thread, outer.clone(), ask("first", RequestState::Pending));
    put(&mut thread, outer.clone(), agent_call("inner"));
    put(&mut thread, inner, ask("nested", RequestState::Pending));
    put(&mut thread, outer.clone(), ask("answered", RequestState::Withdrawn));
    put(&mut thread, outer.clone(), ask("last", RequestState::Pending));
    assert_eq!(ids(&waiting(&thread, &outer)), ["first", "nested", "last"]);
}

#[test]
fn the_search_for_requests_stops_at_its_nesting_depth() {
    let mut thread = Thread::new(ThreadId::from("t"), "test", "/tmp");
    let lane = |n: usize| Lane::Subagent(format!("s{n}"));
    for n in 0..=NESTING + 1 {
        put(&mut thread, lane(n), agent_call(&format!("s{}", n + 1)));
    }
    put(&mut thread, lane(NESTING), ask("deep", RequestState::Pending));
    put(&mut thread, lane(NESTING + 1), ask("too deep", RequestState::Pending));
    assert_eq!(ids(&waiting(&thread, &lane(0))), ["deep"]);
}
