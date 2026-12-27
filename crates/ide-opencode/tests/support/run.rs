//! A session against the stand-in server, with what it heard and what the client sent.
#![expect(clippy::panic, reason = "test support: a failure is the test's report")]

use std::path::PathBuf;
use std::sync::Arc;

use ide_agent_core::testing::wait;
use ide_opencode::{AgentSession, Event, Launch, Session};
use ide_process::Supervisor;
use ide_thread::{EntryKind, Lane, Status, Thread, ThreadId};
use serde_json::Value;

pub(crate) type Events = ide_agent_core::testing::Events<Event>;

pub(crate) struct Run {
    pub(crate) session: Session,
    pub(crate) events: Arc<Events>,
    pub(crate) log: PathBuf,
    pub(crate) supervisor: Supervisor,
}

impl Run {
    /// What the client sent, request by request.
    pub(crate) fn sent(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    pub(crate) fn routes(&self) -> Vec<String> {
        self.sent()
            .iter()
            .map(|r| format!("{} {}", r["method"].as_str().unwrap(), r["path"].as_str().unwrap()))
            .collect()
    }

    pub(crate) fn last(&self, method: &str, path: &str) -> Value {
        self.sent()
            .into_iter()
            .rev()
            .find(|r| r["method"] == method && r["path"] == path)
            .unwrap_or(Value::Null)
    }

    /// Every request was authorized and is an operation of the schema with a body it describes.
    pub(crate) fn conforms(&self) {
        let spec = super::schema::Spec::load();
        for request in self.sent() {
            assert_eq!(request["authorized"], true, "{request}");
            let query = request["query"].as_object().cloned().unwrap_or_default();
            if let Err(error) = spec.check_request(
                request["method"].as_str().unwrap(),
                request["path"].as_str().unwrap(),
                &query,
                &request["body"],
            ) {
                panic!("{error}");
            }
        }
    }
}

pub(crate) fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ide-opencode-session-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub(crate) fn launch(scenario: &str, name: &str) -> (Launch, PathBuf) {
    let dir = folder(name);
    let log = dir.join("sent.ndjson");
    let _ = std::fs::remove_file(&log);
    let env = ide_agent_core::testing::env(&[
        ("OPENCODE_PASSWORD", "from the shell"),
        ("OPENCODE_TEST_SCENARIO", scenario),
        ("OPENCODE_TEST_LOG", &log.to_string_lossy()),
    ]);
    (Launch::new(env!("CARGO_BIN_EXE_opencode-test-server"), env, dir), log)
}

pub(crate) fn start(launch: Launch, log: PathBuf) -> Run {
    let supervisor = Supervisor::new();
    let events = Events::new();
    let thread = Thread::new(ThreadId::from("t"), ide_opencode::AGENT, launch.cwd.clone());
    let session = Session::start(&supervisor, launch, thread, events.sink()).unwrap();
    Run {
        session,
        events,
        log,
        supervisor,
    }
}

pub(crate) fn ready(scenario: &str, name: &str) -> Run {
    let (launch, log) = launch(scenario, name);
    opened(launch, log)
}

pub(crate) fn opened(launch: Launch, log: PathBuf) -> Run {
    let run = start(launch, log);
    wait("an open session", || run.session.is_ready());
    run
}

pub(crate) fn kinds(session: &Session) -> Vec<EntryKind> {
    session.with_thread(|t| t.entries(&Lane::Main).iter().map(|e| e.kind.clone()).collect())
}

pub(crate) fn idle(session: &Session) -> bool {
    session.with_thread(|t| t.status() == Status::Idle)
}
