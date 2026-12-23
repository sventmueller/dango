use std::sync::mpsc::channel;

use ide_agent_core::testing;
use ide_thread::{RequestState, ThreadId, ToolStatus};
use transport::WRITE_QUEUE;

use super::*;

mod property_tests;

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
        Harness::started(name, shared_server, 1, |_| {})
    }

    /// A session that started at `origin` and tells `sink`.
    fn started(name: &str, shared_server: bool, origin: u64, sink: impl Fn(Event) + Send + Sync + 'static) -> Harness {
        let dir = ide_core::testing::scratch(name);
        let script = testing::sleeper(&dir, "codex");
        let mut launch = Launch::new(script.clone(), testing::env(&[]), dir.to_path_buf());
        let supervisor = Supervisor::new();
        let started = ide_agent_core::spawn(&supervisor, &script, launch.command(), "codex").unwrap();
        launch.shared = shared_server;
        let (writer, queue) = Writer::new(WRITE_QUEUE);
        let thread = Thread::new(ThreadId::from("t"), crate::AGENT, dir.to_path_buf());
        let mut state = State::new(thread, origin);
        state.thread_id = Some("main".into());
        state.mapper.set_thread("main");
        let shared = Arc::new(Shared {
            core: Core::new("codex", &supervisor, started.id, started.stderr, state, sink),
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
    assert!(h.session().answer("p1-1", Choice::Option(0)).is_err());
    assert_eq!(h.state_of("permission-p1-1"), Some(RequestState::Pending));
    assert!(h.shared.core.state().asks.contains("p1-1"));
}

#[test]
fn an_answer_is_recorded_once_it_went_out() {
    let h = Harness::new("codex-answer-sent", false);
    h.ask(7, "main");
    h.session().answer("p1-1", Choice::Option(0)).unwrap();
    assert!(
        h.written()
            .iter()
            .any(|m| m["id"] == 7 && m["result"]["decision"] == "accept")
    );
    assert!(matches!(h.state_of("permission-p1-1"), Some(RequestState::Decided(_))));
    assert!(h.shared.core.state().asks.is_empty());
}

#[test]
fn an_answer_meant_for_the_process_before_finds_no_request_of_the_next_one() {
    let before = Harness::new("codex-ask-before", false);
    before.ask(7, "main");
    let after = Harness::started("codex-ask-after", false, 2, |_| {});
    after.ask(7, "main");
    assert!(after.session().answer("p1-1", Choice::Option(0)).is_err());
    assert_eq!(after.state_of("permission-p2-1"), Some(RequestState::Pending));
    assert!(after.written().is_empty());
    after.session().answer("p2-1", Choice::Option(0)).unwrap();
}

#[test]
fn a_request_the_server_resolved_elsewhere_stops_waiting() {
    let h = Harness::new("codex-resolved", false);
    h.ask(7, "main");
    h.note("serverRequest/resolved", json!({"threadId": "main", "requestId": 7}));
    assert_eq!(h.state_of("permission-p1-1"), Some(RequestState::Withdrawn));
    assert!(h.shared.core.state().asks.is_empty());
    assert!(h.session().answer("p1-1", Choice::Option(0)).is_err());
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
    assert_eq!(h.state_of("permission-p1-1"), Some(RequestState::Withdrawn));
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
        answered_by: None,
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
    assert_eq!(h.state_of("permission-p1-1"), Some(RequestState::Withdrawn));
    assert_eq!(h.state_of("shown"), Some(RequestState::Withdrawn));
    let state = h.shared.core.state();
    assert!(state.asks.is_empty());
    assert_eq!(state.thread.activity(), None);
    assert!(!state.thread.busy());
}

#[test]
fn the_end_of_the_server_ends_the_command_that_ran() {
    let h = Harness::new("codex-eof-command", false);
    h.note("turn/started", json!({"threadId": "main", "turn": {"id": "u"}}));
    let command = json!({"type": "commandExecution", "id": "c1", "command": "sleep 60", "cwd": "/w",
        "status": "inProgress", "commandActions": []});
    h.note(
        "item/started",
        json!({"threadId": "main", "turnId": "u", "item": command}),
    );
    let status = || {
        let state = h.shared.core.state();
        match state.thread.entry_by_key("item:u:c1").map(|entry| &entry.kind) {
            Some(ide_thread::EntryKind::ToolCall(call)) => Some(call.status.clone()),
            _ => None,
        }
    };
    assert_eq!(status(), Some(ToolStatus::InProgress));
    h.shared.finish();
    assert_eq!(status(), Some(ToolStatus::Failed));
    assert!(!h.shared.core.state().thread.busy());
}

/// Sends `words` and gives the id of its request and the key it is known by.
fn sent(h: &Harness, words: &str) -> (i64, String) {
    let message = UserMessage {
        text: words.into(),
        ..UserMessage::default()
    };
    h.session().join(message).unwrap();
    let request = h.written().pop().expect("a request");
    (
        request["id"].as_i64().expect("an id"),
        h.session().handed().expect("its key"),
    )
}

#[test]
fn a_turn_is_taken_once_codex_answers_or_begins_it_and_unclear_where_neither_comes() {
    let h = Harness::new("codex-turn-signs", false);
    let (id, key) = sent(&h, "answered");
    assert_eq!(h.session().acceptance(&key), Acceptance::Open, "writing it is no sign");
    h.shared.answered(id, Ok(json!({"turn": {"id": "u1"}})));
    assert_eq!(h.session().acceptance(&key), Acceptance::Taken);

    let h = Harness::new("codex-turn-begun", false);
    let (id, key) = sent(&h, "begun");
    h.note("turn/started", json!({"threadId": "main", "turn": {"id": "u1"}}));
    assert_eq!(h.session().acceptance(&key), Acceptance::Taken);
    h.shared.answered(id, Err(SessionError::Timeout));
    assert_eq!(
        h.session().acceptance(&key),
        Acceptance::Taken,
        "a late answer takes nothing back"
    );

    let h = Harness::new("codex-turn-timeout", false);
    let (id, key) = sent(&h, "lost");
    h.shared.answered(id, Err(SessionError::Timeout));
    assert_eq!(h.session().acceptance(&key), Acceptance::Unclear);

    let h = Harness::new("codex-turn-ended", false);
    let (_, key) = sent(&h, "open");
    h.shared.finish();
    assert_eq!(
        h.session().acceptance(&key),
        Acceptance::Open,
        "the end is no sign either way"
    );
}

#[test]
fn a_turn_that_did_not_start_is_settled_before_the_thread_rests() {
    let shared = Arc::new(std::sync::OnceLock::<std::sync::Weak<Shared>>::new());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (of, at_rest) = (Arc::clone(&shared), Arc::clone(&seen));
    let h = Harness::started("codex-turn-order", false, 1, move |_| {
        let Some(shared) = of.get().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        let state = shared.core.state();
        if state.thread.status() == Status::Idle
            && let Some(key) = state.prompts.newest()
        {
            at_rest.lock().unwrap().push(state.prompts.get(key));
        }
    });
    let (id, _) = sent(&h, "lost");
    seen.lock().unwrap().clear();
    shared.set(Arc::downgrade(&h.shared)).unwrap();
    h.shared.answered(id, Err(SessionError::Timeout));
    let seen = seen.lock().unwrap();
    assert!(!seen.is_empty(), "the thread rests again");
    assert!(seen.iter().all(|stands| *stands == Acceptance::Unclear), "{seen:?}");
}

#[test]
fn a_message_into_a_turn_is_unclear_after_a_timeout_and_absent_where_codex_refused_it_before_the_end() {
    let h = Harness::new("codex-steer-timeout", false);
    h.note("turn/started", json!({"threadId": "main", "turn": {"id": "u1"}}));
    let (id, key) = sent(&h, "lost");
    assert!(h.session().holds(&key));
    h.shared.answered(id, Err(SessionError::Timeout));
    assert!(!h.session().holds(&key));
    assert_eq!(
        h.session().acceptance(&key),
        Acceptance::Unclear,
        "never counted as delivered (E477)"
    );
    let told = format!("{:?}", h.shared.core.state().thread.entries(&ide_thread::Lane::Main));
    assert!(told.contains("ist unklar"), "{told}");

    let (id, taken) = sent(&h, "taken");
    h.shared.answered(id, Ok(json!({"turnId": "u1"})));
    assert_eq!(h.session().acceptance(&taken), Acceptance::Taken);

    let (id, refused) = sent(&h, "refused");
    let refusal = RpcError {
        code: RpcError::INVALID_REQUEST,
        message: "no active turn to steer".into(),
        data: None,
    };
    h.shared
        .answered(id, Err(SessionError::Own(CodexError::Server(refusal))));
    assert_eq!(
        h.session().acceptance(&refused),
        Acceptance::Open,
        "the session sends it again"
    );
    h.shared.finish();
    assert_eq!(
        h.session().acceptance(&refused),
        Acceptance::Absent,
        "Codex provably has not taken it"
    );
}

#[test]
fn a_message_beside_one_that_starts_a_turn_starts_no_second_one() {
    let h = Harness::new("codex-two-prompts", false);
    let (id, _) = sent(&h, "one");
    let second = || h.session().send(testing::message("two"));
    assert_eq!(second(), Err(SessionError::Busy));
    h.shared.answered(id, Ok(json!({"turn": {"id": "u1"}})));
    assert!(second().is_ok());
    let request = h.written().pop().expect("a request");
    assert_eq!(request["method"], method::TURN_STEER, "it joins the accepted turn");
}

#[test]
fn a_stop_before_the_turn_begins_goes_out_once_it_did() {
    let h = Harness::new("codex-stop-early", false);
    sent(&h, "one");
    h.session().cancel();
    assert!(h.written().is_empty(), "no turn to name yet");
    h.note("turn/started", json!({"threadId": "main", "turn": {"id": "u1"}}));
    let stops = h.written();
    assert_eq!(stops.len(), 1, "{stops:?}");
    assert_eq!(stops[0]["method"], method::TURN_INTERRUPT);
    assert_eq!(stops[0]["params"]["turnId"], "u1");
}

#[test]
fn an_answer_lost_after_the_turn_began_leaves_the_turn_running() {
    let h = Harness::new("codex-answer-lost", false);
    let (id, _) = sent(&h, "one");
    h.note("turn/started", json!({"threadId": "main", "turn": {"id": "u1"}}));
    h.shared.answered(id, Err(SessionError::Timeout));
    let state = h.shared.core.state();
    assert_eq!(state.thread.status(), Status::Running);
    assert_eq!(state.mapper.turn(), Some("u1"));
}

#[test]
fn the_end_of_an_older_turn_leaves_the_one_on_its_way() {
    let h = Harness::new("codex-older-end", false);
    let (id, _) = sent(&h, "one");
    let older = json!({"threadId": "main", "turn": {"id": "older", "status": "completed"}});
    h.note("turn/completed", older);
    assert_eq!(h.shared.core.state().thread.status(), Status::Running);
    h.shared.answered(id, Ok(json!({"turn": {"id": "u1"}})));
    assert_eq!(h.shared.core.state().mapper.turn(), Some("u1"));
}

#[test]
fn a_stop_that_withdraws_the_request_shows_the_turn_at_work_until_it_ended() {
    let h = Harness::new("codex-stop-asked", false);
    h.note("turn/started", json!({"threadId": "main", "turn": {"id": "u"}}));
    h.ask(7, "main");
    h.session().cancel();
    assert_eq!(h.state_of("permission-p1-1"), Some(RequestState::Withdrawn));
    assert_eq!(h.shared.core.state().thread.status(), Status::Running);
}
