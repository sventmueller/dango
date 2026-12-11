use std::sync::mpsc::channel;

use ide_agent_core::testing;
use ide_thread::ThreadId;
use transport::WRITE_QUEUE;

use super::*;

#[test]
fn a_panic_on_the_reading_thread_ends_the_session_and_stops_the_server() {
    let dir = ide_core::testing::scratch("codex-reader-panic");
    let script = testing::sleeper(&dir, "codex");
    let mut launch = Launch::new(script, testing::env(&[]), dir.to_path_buf());
    launch.version = Some(crate::TESTED);
    let supervisor = Supervisor::new();
    let (tx, rx) = channel();
    let thread = Thread::new(ThreadId::from("t"), crate::AGENT, dir.to_path_buf());
    let session = Session::start(&supervisor, launch, thread, move |event| drop(tx.send(event))).unwrap();
    let shared = session.shared.clone();
    let end = || shared.core.end_after_panic(|| shared.finish());
    ide_core::panic::contain("codex test", || panic!("in the mapper"), end);
    assert!(testing::hears_end(&rx), "the tab hears the end");
    assert!(session.is_ended());
    assert!(supervisor.wait(session.process(), Duration::from_secs(10)).is_some());
}

/// A session over a process that never speaks, whose writes stay in `queue` for the test to read.
struct Harness {
    shared: Arc<Shared>,
    queue: Receiver<Vec<u8>>,
    supervisor: Supervisor,
    _dir: ide_core::testing::Scratch,
}

impl Harness {
    fn new(name: &str, shared_server: bool) -> Harness {
        let dir = ide_core::testing::scratch(name);
        let script = testing::sleeper(&dir, "codex");
        let mut launch = Launch::new(script.clone(), testing::env(&[]), dir.to_path_buf());
        let supervisor = Supervisor::new();
        let started = ide_agent_core::spawn(&supervisor, &script, launch.command(), "codex").unwrap();
        launch.shared = shared_server;
        let (writer, queue) = Writer::new(WRITE_QUEUE);
        let thread = Thread::new(ThreadId::from("t"), crate::AGENT, dir.to_path_buf());
        let mut state = State::new(thread, 1);
        state.thread_id = Some("main".into());
        state.mapper.set_thread("main");
        let shared = Arc::new(Shared {
            core: Core::new("codex", &supervisor, started.id, started.stderr, state, |_| {}),
            launch,
            writer,
            pending: Mutex::new(HashMap::new()),
            next_id: AtomicI64::new(1),
            next_ask: AtomicU64::new(0),
        });
        Harness {
            shared,
            queue,
            supervisor,
            _dir: dir,
        }
    }

    fn session(&self) -> Session {
        Session {
            shared: self.shared.clone(),
        }
    }

    fn ask(&self, id: i64, thread: &str) {
        let params = json!({"threadId": thread, "turnId": "u", "itemId": format!("c{id}"), "command": "ls"});
        self.shared
            .on_request(Id::Number(id), crate::protocol::method::COMMAND_APPROVAL, &params);
    }

    fn note(&self, method: &str, params: Value) {
        self.shared.on_notification(method, &params);
    }

    fn written(&self) -> Vec<Value> {
        (self.queue.try_iter())
            .filter_map(|line| serde_json::from_slice(&line).ok())
            .collect()
    }

    fn state_of(&self, key: &str) -> Option<RequestState> {
        let state = self.shared.core.state();
        match &state.thread.entry_by_key(key)?.kind {
            ide_thread::EntryKind::PermissionRequest(p) => Some(p.state.clone()),
            ide_thread::EntryKind::Question(q) => Some(q.state.clone()),
            _ => None,
        }
    }

    fn early(&self) -> usize {
        self.shared.core.state().early_requests.len()
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.supervisor.stop(self.shared.core.process(), Duration::ZERO);
    }
}

#[test]
fn an_answer_that_cannot_be_sent_leaves_the_request_waiting() {
    let h = Harness::new("codex-answer-unsent", false);
    h.ask(7, "main");
    h.shared.writer.close();
    assert!(h.session().answer("p1", Choice::Option(0)).is_err());
    assert_eq!(h.state_of("permission-p1"), Some(RequestState::Pending));
    assert!(h.shared.core.state().asks.contains_key("p1"));
}

#[test]
fn an_answer_is_recorded_once_it_went_out() {
    let h = Harness::new("codex-answer-sent", false);
    h.ask(7, "main");
    h.session().answer("p1", Choice::Option(0)).unwrap();
    assert!(
        h.written()
            .iter()
            .any(|m| m["id"] == 7 && m["result"]["decision"] == "accept")
    );
    assert!(matches!(h.state_of("permission-p1"), Some(RequestState::Decided(_))));
    assert!(h.shared.core.state().asks.is_empty());
}

#[test]
fn a_request_the_server_resolved_elsewhere_stops_waiting() {
    let h = Harness::new("codex-resolved", false);
    h.ask(7, "main");
    h.note("serverRequest/resolved", json!({"threadId": "main", "requestId": 7}));
    assert_eq!(h.state_of("permission-p1"), Some(RequestState::Withdrawn));
    assert!(h.shared.core.state().asks.is_empty());
    assert!(h.session().answer("p1", Choice::Option(0)).is_err());
}

fn child_started(h: &Harness) {
    h.note(
        "thread/started",
        json!({"thread": {"id": "child", "parentThreadId": "main", "agentRole": "reviewer"}}),
    );
    h.note("turn/started", json!({"threadId": "child", "turn": {"id": "cu"}}));
}

#[test]
fn the_main_turn_end_withdraws_its_requests_and_keeps_a_childs() {
    let h = Harness::new("codex-turn-end-child", false);
    h.note("turn/started", json!({"threadId": "main", "turn": {"id": "u"}}));
    child_started(&h);
    h.ask(7, "main");
    h.ask(8, "child");
    h.note(
        "turn/completed",
        json!({"threadId": "main", "turn": {"id": "u", "status": "completed"}}),
    );
    assert_eq!(h.state_of("permission-p1"), Some(RequestState::Withdrawn));
    let state = h.shared.core.state();
    assert_eq!(state.asks.len(), 1);
    assert_eq!(state.thread.pending_requests().len(), 1);
    assert_eq!(state.thread.status(), Status::RequiresAction);
}

#[test]
fn an_early_request_attaches_once_its_thread_shows() {
    let h = Harness::new("codex-early-attach", false);
    h.ask(9, "child");
    assert_eq!(h.early(), 1);
    child_started(&h);
    assert_eq!(h.early(), 0);
    assert_eq!(h.shared.core.state().thread.pending_requests().len(), 1);
    assert!(h.written().is_empty());
}

#[test]
fn an_early_request_whose_thread_never_shows_is_declined_at_the_turn_end() {
    let h = Harness::new("codex-early-turn-end", false);
    h.ask(9, "ghost");
    assert!(h.written().is_empty());
    h.note(
        "turn/completed",
        json!({"threadId": "main", "turn": {"id": "u", "status": "completed"}}),
    );
    assert_eq!(h.early(), 0);
    let written = h.written();
    assert!(
        written
            .iter()
            .any(|m| m["id"] == 9 && m["result"]["decision"] == "decline")
    );
}

#[test]
fn an_early_request_is_declined_after_its_wait() {
    let h = Harness::new("codex-early-timeout", false);
    h.ask(9, "ghost");
    h.ask(10, "ghost");
    if let Some(first) = h.shared.core.state().early_requests.first_mut() {
        first.since = std::time::Instant::now()
            .checked_sub(tasks::EARLY_WAIT + Duration::from_secs(1))
            .unwrap();
    }
    h.shared.expire_early_requests(false);
    assert_eq!(h.early(), 1);
    let written = h.written();
    assert_eq!(written.len(), 1);
    assert_eq!(written[0]["id"], 9);
    assert_eq!(written[0]["result"]["decision"], "decline");
}

#[test]
fn past_the_limit_an_early_request_is_declined_at_once() {
    let h = Harness::new("codex-early-limit", false);
    let limit = i64::try_from(tasks::EARLY_LIMIT).unwrap();
    for id in 0..limit {
        h.ask(100 + id, "ghost");
    }
    assert!(h.written().is_empty());
    h.ask(1, "ghost");
    let written = h.written();
    assert_eq!(written.len(), 1);
    assert_eq!(written[0]["id"], 1);
    assert_eq!(written[0]["result"]["decision"], "decline");
    assert!(written[0].get("error").is_none());
}

#[test]
fn on_a_shared_server_an_early_request_is_left_to_its_client() {
    let h = Harness::new("codex-early-shared", true);
    h.ask(9, "ghost");
    assert_eq!(h.early(), 1);
    h.shared.expire_early_requests(true);
    assert_eq!(h.early(), 0);
    assert!(h.written().is_empty());
}

#[test]
fn the_end_of_the_server_withdraws_everything_and_ends_compaction_even_when_idle() {
    let h = Harness::new("codex-eof-idle", false);
    h.ask(7, "main");
    let preview = ide_thread::Question {
        request_id: None,
        tool_call: String::new(),
        items: Vec::new(),
        state: RequestState::Pending,
    };
    h.shared.core.apply(vec![
        crate::mapping::put(
            "shown".into(),
            SystemTime::now(),
            ide_thread::EntryKind::Question(preview),
        ),
        Update::Activity(Some(ide_thread::Activity::Compacting)),
        Update::Status(Status::Idle),
    ]);
    h.shared.core.set_stopping();
    h.shared.finish();
    assert_eq!(h.state_of("permission-p1"), Some(RequestState::Withdrawn));
    assert_eq!(h.state_of("shown"), Some(RequestState::Withdrawn));
    let state = h.shared.core.state();
    assert!(state.asks.is_empty());
    assert_eq!(state.thread.activity(), None);
    assert!(!state.thread.busy());
}
