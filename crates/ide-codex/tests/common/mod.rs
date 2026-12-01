//! Helpers of the session tests: a session against the stand-in, what it sent, and a check of JSON against the
//! schema Codex 0.172 generates.

#![allow(dead_code, reason = "each test file uses a part of the helpers")]
#![allow(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_codex::{AgentSession, Event, Launch, Session};
use ide_process::Supervisor;
use ide_thread::{Thread, ThreadId, UserMessage};
use serde_json::Value;

#[derive(Default)]
pub(crate) struct Events(pub(crate) Mutex<Vec<Event>>);

impl Events {
    pub(crate) fn has(&self, wanted: impl Fn(&Event) -> bool) -> bool {
        self.0.lock().unwrap().iter().any(wanted)
    }
}

pub(crate) struct Run {
    pub session: Session,
    pub events: Arc<Events>,
    pub log: PathBuf,
    _supervisor: Supervisor,
}

impl Run {
    /// What the client sent, line by line.
    pub(crate) fn sent(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    pub(crate) fn sent_methods(&self) -> Vec<String> {
        self.sent()
            .iter()
            .filter_map(|m| m["method"].as_str().map(str::to_string))
            .collect()
    }

    pub(crate) fn last(&self, method: &str) -> Value {
        self.sent()
            .into_iter()
            .rev()
            .find(|m| m["method"] == method)
            .unwrap_or(Value::Null)
    }
}

pub(crate) fn launch(scenario: &str, name: &str) -> (Launch, PathBuf) {
    let dir = std::env::temp_dir().join(format!("ide-codex-extra-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("sent.ndjson");
    let _ = std::fs::remove_file(&log);
    let env = vec![
        ("PATH".into(), "/usr/bin:/bin".into()),
        ("CODEX_TEST_SCENARIO".into(), scenario.into()),
        ("CODEX_TEST_LOG".into(), log.to_string_lossy().into_owned()),
    ];
    (Launch::new(env!("CARGO_BIN_EXE_codex-test-server"), env, dir), log)
}

pub(crate) fn start(launch: Launch, log: PathBuf) -> Run {
    let supervisor = Supervisor::new();
    let events = Arc::new(Events::default());
    let heard = events.clone();
    let thread = Thread::new(ThreadId::from("t"), ide_codex::AGENT, launch.cwd.clone());
    let session = Session::start(&supervisor, launch, thread, move |e| heard.0.lock().unwrap().push(e)).unwrap();
    Run {
        session,
        events,
        log,
        _supervisor: supervisor,
    }
}

pub(crate) fn wait(what: &str, check: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !check() {
        assert!(Instant::now() < deadline, "waited in vain: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub(crate) fn ready(scenario: &str, name: &str) -> Run {
    let (launch, log) = launch(scenario, name);
    let run = start(launch, log);
    wait("an open thread", || run.session.is_ready());
    run
}

/// A session with the shared server, whose Remote Control is off.
pub(crate) fn ready_shared(name: &str) -> Run {
    let (mut launch, log) = launch("basic", name);
    let home = launch.cwd.join("codex-home");
    let _ = std::fs::remove_dir_all(&home);
    launch
        .env
        .push(("CODEX_HOME".into(), home.to_string_lossy().into_owned()));
    launch.shared = true;
    let run = start(launch, log);
    wait("an open thread", || run.session.is_ready());
    run
}

pub(crate) fn message(text: &str) -> UserMessage {
    UserMessage {
        text: text.into(),
        ..UserMessage::default()
    }
}

/// Waits for `reply` at most 15 seconds, so a reply that never comes fails the test instead of hanging it.
pub(crate) fn answer<T: Send + 'static>(reply: ide_codex::Reply<T>) -> Result<T, ide_codex::SessionError> {
    let (tx, rx) = std::sync::mpsc::channel();
    reply.then(move |result| drop(tx.send(result)));
    rx.recv_timeout(Duration::from_secs(15)).expect("an answer in time")
}

/// The schema `name` of `tests/fixtures/schema-0.172`.
pub(crate) fn schema(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/schema-0.172/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap()
}

/// Checks `value` against the schema `name`; for parameters, `strict` also refuses top-level fields it does not
/// define.
pub(crate) fn check(name: &str, value: &Value, strict: bool) {
    let root = schema(name);
    if let Err(why) = valid(&root, &root, value, "$") {
        panic!("{name}: {why}\n{value:#}");
    }
    if strict && let (Some(defined), Some(given)) = (root["properties"].as_object(), value.as_object()) {
        for key in given.keys() {
            assert!(defined.contains_key(key), "{name}: {key} is not in the schema");
        }
    }
}

fn kind_fits(kind: &str, value: &Value) -> bool {
    match kind {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "integer" => value.is_i64() || value.is_u64(),
        "number" => value.is_number(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        _ => true,
    }
}

/// The part of JSON Schema draft 7 the generated schema uses: `$ref`, `allOf`, `anyOf`, `oneOf`, `enum`, `type`,
/// `required`, `properties`, `additionalProperties` and `items`.
fn valid(root: &Value, node: &Value, value: &Value, at: &str) -> Result<(), String> {
    if let Some(target) = node["$ref"].as_str() {
        let name = target.trim_start_matches("#/definitions/");
        return valid(root, &root["definitions"][name], value, at);
    }
    for part in node["allOf"].as_array().into_iter().flatten() {
        valid(root, part, value, at)?;
    }
    for alternatives in ["anyOf", "oneOf"] {
        if let Some(options) = node[alternatives].as_array()
            && !options.iter().any(|o| valid(root, o, value, at).is_ok())
        {
            return Err(format!("{at}: no variant of {alternatives} fits"));
        }
    }
    if let Some(allowed) = node["enum"].as_array()
        && !allowed.contains(value)
    {
        return Err(format!("{at}: {value} is not one of {allowed:?}"));
    }
    let fits = match &node["type"] {
        Value::String(kind) => kind_fits(kind, value),
        Value::Array(kinds) => kinds.iter().filter_map(Value::as_str).any(|k| kind_fits(k, value)),
        _ => true,
    };
    if !fits {
        return Err(format!("{at}: {value} is no {}", node["type"]));
    }
    if let Some(object) = value.as_object() {
        for required in node["required"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if !object.contains_key(required) {
                return Err(format!("{at}: {required} is missing"));
            }
        }
        for (key, field) in object {
            let place = format!("{at}.{key}");
            match (node["properties"].get(key), &node["additionalProperties"]) {
                (Some(schema), _) => valid(root, schema, field, &place)?,
                (None, Value::Bool(false)) => return Err(format!("{place} is not allowed")),
                (None, extra @ Value::Object(_)) => valid(root, extra, field, &place)?,
                _ => {}
            }
        }
    }
    if let (Some(items), Some(schema)) = (value.as_array(), node.get("items")) {
        for (n, item) in items.iter().enumerate() {
            valid(root, schema, item, &format!("{at}[{n}]"))?;
        }
    }
    Ok(())
}
