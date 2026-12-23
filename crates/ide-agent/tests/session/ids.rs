//! Calls whose provider gives them ids it gave before, and what a request shows once it is answered or withdrawn.

use super::*;

/// What the reading calls of `thread` show, in order.
fn outputs(thread: &ide_thread::Thread) -> Vec<Option<ToolOutput>> {
    let calls = entries(thread).into_iter().filter_map(|entry| match entry.kind {
        EntryKind::ToolCall(call) => Some(call.output),
        _ => None,
    });
    calls.collect()
}

#[test]
fn calls_with_the_same_id_keep_their_own_cards_and_results_also_when_resumed() {
    let project = Project::new("same-id");
    let store = project.0.join("threads/t1.json");
    std::fs::write(project.root().join("a.txt"), "first\n").unwrap();
    std::fs::write(project.root().join("b.txt"), "second\n").unwrap();
    let read = |path: &str| ("call_0", "read_file", json!({"path": path}));
    let stub = Stub::script(vec![
        calls(&[read("a.txt"), read("b.txt")]),
        calls(&[read("b.txt")]),
        says("Read."),
    ])
    .unwrap();
    let config = config(&stub, &project, Approval::All, false, Some(store));
    let run = start(config.clone());
    send(&run, "read");
    let live = outputs(&idle(&run));
    let shows = |output: &Option<ToolOutput>, text: &str| matches!(output, Some(ToolOutput::Text(shown)) if shown.contains(text));
    assert!(
        matches!(live.as_slice(), [a, b, c] if shows(a, "first") && shows(b, "second") && shows(c, "second")),
        "{live:?}"
    );
    let ids: Vec<Value> = [1, 2]
        .into_iter()
        .flat_map(|request| sent_results(&stub, request))
        .map(|result| result["tool_use_id"].clone())
        .collect();
    assert_eq!(ids, ["call_0", "call_0-2", "call_0-3"]);
    let resumed = Session::resume(config, |_| {}).unwrap().snapshot();
    let resumed = outputs(&resumed);
    assert!(
        matches!(resumed.as_slice(), [a, b, c] if shows(a, "first") && shows(b, "second") && shows(c, "second")),
        "{resumed:?}"
    );
}

/// The state of the request `id`, and whether the thread waits for the user.
fn request_state(run: &Run, id: &str) -> (RequestState, bool) {
    run.session.with_thread(|thread| {
        let EntryKind::PermissionRequest(asked) = &thread.entry_by_key(id).unwrap().kind else {
            panic!()
        };
        (
            asked.state.clone(),
            thread.status() == ide_thread::Status::RequiresAction,
        )
    })
}

#[test]
fn a_request_shows_its_end_as_soon_as_it_is_answered_or_withdrawn() {
    let project = Project::new("answered-at-once");
    let write = |id| calls(&[(id, "write_file", json!({"path": "a.txt", "content": "a"}))]);
    let stub = Stub::script(vec![write("w1"), write("w2")]).unwrap();
    let run = start(config(&stub, &project, Approval::Manual, false, None));
    send(&run, "write");
    let (first, ..) = pending_request(&run);
    run.session.answer(&first, Choice::Dismiss).unwrap();
    let (state, _) = request_state(&run, &first);
    assert_eq!(state, RequestState::Decided(Decision::Denied { message: None }));
    let (second, ..) = pending_request(&run);
    run.session.cancel();
    assert_eq!(request_state(&run, &second), (RequestState::Withdrawn, false));
    assert_eq!(
        run.session.answer(&second, Choice::Option(0)),
        Err(SessionError::NoRequest)
    );
    idle(&run);
}
