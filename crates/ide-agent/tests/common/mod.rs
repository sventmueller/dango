//! What the tests of the agent's turns share: a scratch project, the stub provider's streams and a running session.
#![expect(
    clippy::expect_used,
    clippy::panic,
    reason = "test support: a failure is the test's report"
)]

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use ide_agent::stub::{Answer, Stub};
use ide_agent::{
    ApiKey, Approval, Config, Endpoint, Event, Http, Policy, PriceTable, Profile, Provider, ProviderKind, Session,
    Workspace,
};
use ide_thread::{
    Change, Entry, EntryKind, Field, Lane, Notice, PermissionRequest, Status, Thread, ThreadId, UserMessage,
};
use serde_json::{Value, json};

/// A scratch project with a file to work on, removed when dropped.
pub(crate) struct Project(pub ide_core::testing::Scratch);

impl Project {
    pub(crate) fn new(name: &str) -> Project {
        let dir = ide_core::testing::scratch(&format!("agent-session-{name}"));
        std::fs::create_dir_all(dir.join("project/src")).unwrap();
        std::fs::write(
            dir.join("project/src/main.rs"),
            "fn main() {\n    println!(\"hello\");\n}\n",
        )
        .unwrap();
        Project(dir)
    }

    pub(crate) fn root(&self) -> PathBuf {
        self.0.join("project").canonicalize().unwrap()
    }
}

pub(crate) fn event(name: &str, value: &Value) -> String {
    format!("event: {name}\ndata: {value}\n\n")
}

/// An Anthropic stream that answers `text` and ends the turn.
pub(crate) fn says(text: &str) -> Answer {
    let mut stream = event(
        "message_start",
        &json!({"type": "message_start", "message": {"model": "claude-opus-5-5", "usage": {"input_tokens": 200, "output_tokens": 1}}}),
    );
    stream.push_str(&event(
        "content_block_start",
        &json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
    ));
    stream.push_str(&event(
        "content_block_delta",
        &json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": text}}),
    ));
    stream.push_str(&event(
        "message_delta",
        &json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 10}}),
    ));
    stream.push_str(&event("message_stop", &json!({"type": "message_stop"})));
    Answer::events(&stream)
}

pub(crate) struct Run {
    pub session: Arc<Session>,
    pub events: Arc<Mutex<Vec<Event>>>,
    /// Hears of the end of each turn.
    ended: Receiver<()>,
    /// Hears the id of each permission request once.
    asked: Receiver<String>,
}

impl Run {
    /// The session `open` makes with what hears its events.
    pub(crate) fn of(open: impl FnOnce(Box<dyn Fn(Event) + Send + Sync>) -> Session) -> Run {
        let events = Arc::new(Mutex::new(Vec::new()));
        let (end, ended) = channel();
        let (ask, asked) = channel();
        let told = Mutex::new(HashSet::new());
        let session = Arc::new_cyclic(|me: &Weak<Session>| {
            let (me, heard) = (me.clone(), events.clone());
            open(Box::new(move |event| {
                let status =
                    matches!(&event, Event::Changed(changes) if changes.contains(&Change::Header(Field::Status)));
                let changed = matches!(&event, Event::Changed(_));
                heard.lock().unwrap().push(event);
                if changed && let Some(session) = me.upgrade() {
                    for request in waiting(&session) {
                        if told.lock().unwrap().insert(request.request_id.clone()) {
                            let _ = ask.send(request.request_id);
                        }
                    }
                }
                if status && me.upgrade().is_some_and(|session| rests(&session)) {
                    let _ = end.send(());
                }
            }))
        });
        Run {
            session,
            events,
            ended,
            asked,
        }
    }
}

/// The permission requests of `session` that wait for the user.
fn waiting(session: &Session) -> Vec<PermissionRequest> {
    session.with_thread(|thread| {
        let requests = thread.pending_requests().into_iter();
        requests
            .filter_map(|entry| match &entry.kind {
                EntryKind::PermissionRequest(request) => Some(request.clone()),
                _ => None,
            })
            .collect()
    })
}

/// Whether no turn of `session` runs.
fn rests(session: &Session) -> bool {
    !session.is_running() && session.with_thread(|thread| thread.status() == Status::Idle)
}

pub(crate) fn config(
    stub: &Stub,
    project: &Project,
    approval: Approval,
    sandbox: bool,
    store: Option<PathBuf>,
) -> Config {
    let endpoint = Endpoint::new("stub", ProviderKind::AnthropicCompatible, "Stub", &stub.url());
    let environment: Vec<(String, String)> = std::env::vars().collect();
    let workspace = Workspace::new(
        &project.root(),
        environment,
        ide_process::Supervisor::new(),
        Http::new(),
    )
    .unwrap();
    Config {
        thread: ThreadId::from("t1"),
        provider: Provider::new(endpoint, ApiKey::new("k"), Http::new()),
        model: "claude-opus-5-5".into(),
        effort: Some("high".into()),
        workspace,
        policy: Policy {
            profile: Profile::Write,
            approval,
            sandbox,
            rules: vec![],
            order: false,
            grants: Vec::new(),
        },
        prices: PriceTable::default(),
        listed_price: Some(ide_agent::Price::new(4.0, 20.0)),
        context_size: Some(1_000_000),
        max_tokens: None,
        store,
        wording: Arc::new(ide_agent::Plain),
    }
}

pub(crate) fn start(config: Config) -> Run {
    Run::of(|hear| Session::start(config, hear))
}

pub(crate) fn send(run: &Run, text: &str) {
    run.session
        .send(UserMessage {
            text: text.into(),
            ..UserMessage::default()
        })
        .unwrap();
}

/// The next permission request nobody asked for yet.
pub(crate) fn next_request(run: &Run) -> PermissionRequest {
    let id = run.asked.recv_timeout(Duration::from_secs(20));
    let id = id.expect("a permission request");
    let request = waiting(&run.session)
        .into_iter()
        .find(|request| request.request_id == id);
    request.expect("the request waits")
}

/// The thread once the turn sent last ended; each turn's end counts once.
pub(crate) fn idle(run: &Run) -> Thread {
    let ended = run.ended.recv_timeout(Duration::from_secs(20));
    let thread = run.session.snapshot();
    assert!(
        ended.is_ok() && rests(&run.session),
        "waited in vain for the turn's end: {:#?}",
        thread.entries(&Lane::Main)
    );
    thread
}

pub(crate) fn entries(thread: &Thread) -> Vec<Entry> {
    thread.entries(&Lane::Main).iter().map(|e| (**e).clone()).collect()
}

pub(crate) fn tool(thread: &Thread, id: &str) -> ide_thread::ToolCall {
    match &thread.entry_by_key(id).expect(id).kind {
        EntryKind::ToolCall(call) => call.clone(),
        other => panic!("{other:?}"),
    }
}

pub(crate) fn sent_results(stub: &Stub, request: usize) -> Vec<Value> {
    let body = stub.seen()[request].json();
    let last = body["messages"].as_array().unwrap().last().unwrap().clone();
    last["content"].as_array().unwrap().clone()
}

pub(crate) fn notices(thread: &Thread) -> Vec<Notice> {
    entries(thread)
        .iter()
        .filter_map(|e| match &e.kind {
            EntryKind::Notice(n) => Some(n.clone()),
            _ => None,
        })
        .collect()
}
