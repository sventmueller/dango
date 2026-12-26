//! What the own agent keeps of a conversation on the disk, and that it takes a message only with it.

use ide_agent_core::Acceptance;

use super::*;

#[test]
fn a_stored_thread_handed_over_is_replayed_behind_the_caller_and_then_goes_on() {
    let project = Project::new("replay-behind");
    let store = project.0.join("threads/behind.json");
    let stub = Stub::script(vec![says("First answer."), says("Second answer.")]).unwrap();
    let first = start(config(&stub, &project, Approval::Manual, false, Some(store.clone())));
    send(&first, "Hello");
    idle(&first);
    let stored = ide_agent::store::load(&store).unwrap();
    let config = config(&stub, &project, Approval::Manual, false, Some(store));
    let run = Run::of(|hear| Session::resume_stored(config, stored, hear));
    wait_for(&run, "the first answer", |t| {
        says_text(t, "First answer.") && !run.session.is_running()
    });
    send(&run, "Again");
    wait_for(&run, "the second answer", |t| says_text(t, "Second answer."));
}

#[test]
fn a_message_is_taken_once_the_conversation_with_it_is_on_the_disk() {
    let project = Project::new("message-taken");
    let store = project.0.join("threads/taken.json");
    let stub = Stub::script(vec![says("First answer."), says("Second answer.")]).unwrap();
    let kept = start(config(&stub, &project, Approval::Manual, false, Some(store.clone())));
    send(&kept, "Hello");
    let key = kept.session.handed().expect("its key");
    idle(&kept);
    assert_eq!(kept.session.acceptance(&key), Acceptance::Taken);
    assert!(stored_messages(&store) > 0);

    let blocked = project.0.join("a-file");
    std::fs::write(&blocked, "no folder").unwrap();
    let lost = start(config(
        &stub,
        &project,
        Approval::Manual,
        false,
        Some(blocked.join("x.json")),
    ));
    send(&lost, "Hello");
    let key = lost.session.handed().expect("its key");
    idle(&lost);
    assert_eq!(
        lost.session.acceptance(&key),
        Acceptance::Open,
        "a conversation that could not be kept is gone with the app"
    );
}

#[test]
fn a_message_the_first_save_missed_is_taken_with_the_next_one_that_succeeds() {
    let project = Project::new("message-taken-later");
    let folder = project.0.join("threads");
    std::fs::write(&folder, "no folder yet").unwrap();
    let stub = Stub::script(vec![calls(&[("d0", "diagnostics", json!({}))]), says("Back.")]).unwrap();
    let (entered, receive) = std::sync::mpsc::channel();
    let mut config = config(&stub, &project, Approval::All, false, Some(folder.join("t.json")));
    config.workspace = config.workspace.with_diagnostics(Arc::new(GatedDiagnostics(entered)));
    let run = start(config);
    send(&run, "Hello");
    let key = run.session.handed().expect("its key");
    let release = receive.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(run.session.acceptance(&key), Acceptance::Open);
    std::fs::remove_file(&folder).unwrap();
    release.send(()).unwrap();
    idle(&run);
    assert_eq!(run.session.acceptance(&key), Acceptance::Taken);
}

/// The thread as a process killed now leaves it behind.
pub(super) fn left_behind(store: &Path) -> PathBuf {
    let left = store.with_file_name("left.json");
    std::fs::copy(store, &left).unwrap();
    left
}

/// The thread `left` behind while `call` waited for the user goes on, with a result for that call.
pub(super) fn goes_on_with_an_answer_to(call: &str, stub: &Stub, project: &Project, left: PathBuf) {
    let resumed = config(stub, project, Approval::Manual, false, Some(left));
    let run = Run::of(|hear| Session::resume(resumed, hear).unwrap());
    send(&run, "go on");
    idle(&run);
    let body = stub.seen().last().unwrap().json();
    let answered = (body["messages"].as_array().unwrap().iter())
        .filter_map(|message| message["content"].as_array())
        .flatten()
        .any(|block| block["type"] == "tool_result" && block["tool_use_id"] == call);
    assert!(
        answered,
        "a call without its result is refused by every provider: {body:#}"
    );
}

fn says_text(thread: &ide_thread::Thread, text: &str) -> bool {
    entries(thread)
        .iter()
        .any(|e| matches!(&e.kind, EntryKind::AgentMessage(m) if m.markdown == text))
}
