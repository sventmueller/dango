//! A conversation another session takes over from one whose turn hangs.

use super::*;

#[test]
fn a_conversation_goes_on_in_a_new_session_and_the_hung_turn_before_reaches_it_no_more() {
    let project = Project::new("renew");
    let store = project.0.join("threads/t1.json");
    let stub = Stub::script(vec![calls(&[("d0", "diagnostics", json!({}))]), says("Back.")]).unwrap();
    let (entered, receive) = std::sync::mpsc::channel();
    let mut config = config(&stub, &project, Approval::All, false, Some(store.clone()));
    config.workspace = config.workspace.with_diagnostics(Arc::new(GatedDiagnostics(entered)));
    let run = start(config);
    send(&run, "hang");
    let release = receive.recv_timeout(Duration::from_secs(5)).unwrap();
    run.session.cancel();
    assert!(run.session.is_running(), "its call hangs");

    let events = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = events.clone();
    let session = run.session.renew(move |event| sink.lock().unwrap().push(event));
    let renewed = Run { session, events };
    assert!(!renewed.session.is_running());
    assert_eq!(tool(&renewed.session.snapshot(), "d0").status, ToolStatus::Failed);
    send(&renewed, "go on");
    idle(&renewed);
    let results = sent_results(&stub, 1);
    assert_eq!(results[0]["tool_use_id"], "d0");
    assert_eq!(results[0]["is_error"], true);
    let kept = || std::fs::read_to_string(&store).unwrap_or_default();
    wait_for(&renewed, "the stored answer", |_| kept().contains("Back."));

    release.send(()).unwrap();
    wait_for(&run, "the hung turn's end", |_| !run.session.is_running());
    assert!(kept().contains("Back."), "the old session keeps nothing any more");
    assert_eq!(stub.seen().len(), 2, "the hung turn asked the model nothing more");
}
