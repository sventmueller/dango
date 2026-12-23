//! A panic on the turn's thread ends the turn, not the session.

use ide_thread::{ErrorKind, Status};

use super::*;

/// Diagnostics that panic when asked.
struct Panicking;

impl ide_agent::Diagnostics for Panicking {
    fn diagnostics(&self, _path: Option<&Path>) -> Option<Vec<ide_agent::Diagnostic>> {
        panic!("in the diagnostics")
    }
}

#[test]
fn a_panic_in_a_turn_closes_it_with_its_cards_and_the_next_message_goes_on() {
    let project = Project::new("panic");
    let store = project.0.join("threads/t1.json");
    let write = json!({"path": "a.txt", "content": "a"});
    let stub = Stub::script(vec![
        calls(&[("d0", "diagnostics", json!({})), ("w0", "write_file", write)]),
        says("Back."),
    ])
    .unwrap();
    let mut config = config(&stub, &project, Approval::All, false, Some(store.clone()));
    config.workspace = config.workspace.with_diagnostics(Arc::new(Panicking));
    let run = start(config);
    send(&run, "check");
    let thread = idle(&run);
    for id in ["d0", "w0"] {
        assert_eq!(tool(&thread, id).status, ToolStatus::Failed, "{id}");
    }
    assert!(
        matches!(notices(&thread).last(), Some(Notice::Error { kind: ErrorKind::Turn, message }) if message == "Crashed"),
        "{:?}",
        notices(&thread)
    );

    send(&run, "go on");
    let thread = idle(&run);
    assert_eq!(thread.status(), Status::Idle);
    let results = sent_results(&stub, 1);
    let answered: Vec<&Value> = results.iter().filter(|block| block["type"] == "tool_result").collect();
    assert_eq!(answered.len(), 2, "no call stays without an answer: {results:?}");
    assert!(answered.iter().all(|block| block["is_error"] == true));
    assert!(std::fs::read_to_string(&store).unwrap().contains("Back."));
}

#[test]
fn a_panic_of_the_one_who_hears_an_event_does_not_end_the_turn() {
    let project = Project::new("panic-sink");
    let stub = Stub::script(vec![says("Heard.")]).unwrap();
    let config = config(&stub, &project, Approval::Manual, false, None);
    let run = Run::of(|hear| {
        Session::start(config, move |event| {
            hear(event);
            panic!("in the sink")
        })
    });
    send(&run, "hello");
    let thread = idle(&run);
    assert!(notices(&thread).is_empty(), "{:?}", notices(&thread));
    assert!(
        entries(&thread)
            .iter()
            .any(|e| matches!(&e.kind, EntryKind::AgentMessage(m) if m.markdown == "Heard."))
    );
}

#[test]
fn the_thread_runs_as_soon_as_a_message_is_sent() {
    let project = Project::new("busy-at-once");
    let quick = says("Done.");
    let slow = Answer {
        parts: vec![(Duration::from_millis(400), quick.parts[0].1.clone())],
        ..quick
    };
    let stub = Stub::script(vec![slow]).unwrap();
    let run = start(config(&stub, &project, Approval::Manual, false, None));
    send(&run, "hello");
    let thread = run.session.snapshot();
    assert!(run.session.is_running());
    assert_eq!(thread.status(), Status::Running);
    assert_eq!(idle(&run).title(), "hello");
}
