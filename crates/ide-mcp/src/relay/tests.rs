use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use serde_json::json;

use super::*;
use crate::catalog::{Group, Offered};

const SOON: Duration = Duration::from_secs(10);

/// Hands each line written to a test.
struct Lines(Sender<Value>, Vec<u8>);

impl Write for Lines {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.1.extend_from_slice(bytes);
        while let Some(end) = self.1.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.1.drain(..=end).collect();
            self.0.send(serde_json::from_slice(&line)?).map_err(io::Error::other)?;
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// An app that takes the connections a test handed in, one after the other.
#[derive(Default)]
struct Stage {
    runs: Mutex<Vec<UnixStream>>,
    starts: Mutex<Vec<UnixStream>>,
}

impl App for Stage {
    fn connect(&self) -> io::Result<UnixStream> {
        self.runs
            .lock()
            .unwrap()
            .pop()
            .ok_or(io::ErrorKind::ConnectionRefused.into())
    }

    fn start(&self, _: &Place) -> io::Result<UnixStream> {
        self.starts.lock().unwrap().pop().ok_or(io::ErrorKind::NotFound.into())
    }
}

struct Agent {
    to: Option<io::PipeWriter>,
    from: Receiver<Value>,
    done: Option<std::thread::JoinHandle<()>>,
    _folder: ide_core::testing::Scratch,
}

impl Agent {
    fn new(name: &str, stage: Stage, off: &[&str]) -> Agent {
        let folder = ide_core::testing::scratch(name);
        let place = Place {
            app: folder.to_path_buf(),
            bundle_id: "id".into(),
            off: off.iter().map(|off| (*off).to_owned()).collect(),
            offered: Offered {
                code: true,
                browser: false,
                running: true,
                mac: false,
            },
        };
        place.write(&folder).unwrap();
        let (read, to) = io::pipe().unwrap();
        let (sent, from) = channel();
        let at = folder.to_path_buf();
        let hello = Hello {
            client: Some("claude".into()),
            ..Hello::default()
        };
        let done = std::thread::spawn(move || {
            run(BufReader::new(read), Lines(sent, Vec::new()), &hello, &at, &stage).unwrap();
        });
        Agent {
            to: Some(to),
            from,
            done: Some(done),
            _folder: folder,
        }
    }

    fn says(&mut self, message: &Value) {
        write_line(self.to.as_mut().unwrap(), message).unwrap();
    }

    fn calls(&mut self, id: u64, tool: &str) {
        self.says(&json!({"id": id, "method": "tools/call", "params": {"name": tool, "arguments": {}}}));
    }

    fn hears(&self) -> Value {
        self.from.recv_timeout(SOON).unwrap()
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        self.to = None;
        self.done.take().unwrap().join().unwrap();
    }
}

fn text(answer: &Value) -> &str {
    answer["result"]["content"][0]["text"].as_str().unwrap()
}

/// The app's end of a link, past its greeting.
fn greeted(app: UnixStream) -> BufReader<UnixStream> {
    app.set_read_timeout(Some(SOON)).unwrap();
    let mut app = BufReader::new(app);
    let hello: Hello = read_line(&mut app).unwrap().unwrap();
    assert_eq!(hello.client.as_deref(), Some("claude"));
    app
}

#[test]
fn answers_reach_the_call_they_belong_to_in_any_order() {
    let (here, there) = UnixStream::pair().unwrap();
    let mut agent = Agent::new(
        "relay-order",
        Stage {
            runs: Mutex::new(vec![here]),
            ..Stage::default()
        },
        &[],
    );
    agent.calls(1, "workspaces");
    agent.calls(2, "push");
    let mut app = greeted(there);
    let first: Asked = read_line(&mut app).unwrap().unwrap();
    let second: Asked = read_line(&mut app).unwrap().unwrap();
    for (id, said) in [(second.id, "second"), (first.id, "first")] {
        let answer = Answer::Called(Outcome::text(said));
        write_line(app.get_mut(), &Told { id, answer }).unwrap();
    }
    let (one, two) = (agent.hears(), agent.hears());
    assert_eq!((&one["id"], text(&one)), (&json!(2), "second"));
    assert_eq!((&two["id"], text(&two)), (&json!(1), "first"));
}

#[test]
fn a_cancelled_call_is_told_to_the_app_and_never_answered() {
    let (here, there) = UnixStream::pair().unwrap();
    let mut agent = Agent::new(
        "relay-cancel",
        Stage {
            runs: Mutex::new(vec![here]),
            ..Stage::default()
        },
        &[],
    );
    agent.calls(1, "workspaces");
    agent.says(&json!({"method": "notifications/cancelled", "params": {"requestId": 1}}));
    let mut app = greeted(there);
    let asked: Asked = read_line(&mut app).unwrap().unwrap();
    let cancelled: Asked = read_line(&mut app).unwrap().unwrap();
    assert_eq!((cancelled.id, cancelled.what), (asked.id, What::Cancel));
    let answer = Answer::Called(Outcome::text("late"));
    write_line(app.get_mut(), &Told { id: asked.id, answer }).unwrap();
    agent.says(&json!({"id": 9, "method": "ping"}));
    assert_eq!(agent.hears()["id"], 9);
}

#[test]
fn an_app_that_ends_fails_what_it_owed_and_is_reached_again() {
    let (here, there) = UnixStream::pair().unwrap();
    let (again, back) = UnixStream::pair().unwrap();
    let mut agent = Agent::new(
        "relay-again",
        Stage {
            runs: Mutex::new(vec![again, here]),
            ..Stage::default()
        },
        &[],
    );
    agent.calls(1, "push");
    let mut app = greeted(there);
    let _: Asked = read_line(&mut app).unwrap().unwrap();
    drop(app);
    assert!(text(&agent.hears()).contains("may have acted"));
    agent.calls(2, "push");
    let mut app = greeted(back);
    let asked: Asked = read_line(&mut app).unwrap().unwrap();
    assert!(matches!(asked.what, What::Call { name, .. } if name == "push"));
}

#[test]
fn a_link_that_ends_fails_only_what_went_out_on_it() {
    let (sent, from) = channel();
    let owed = |id: u64, link: u64, lists: bool| {
        let line = json!({"id": id, "method": "tools/list"}).to_string();
        let Heard::List(request) = hear(&line) else {
            panic!("a list");
        };
        let wants = if lists { Wants::Tools } else { Wants::Outcome };
        (id, Owed { request, link, wants })
    };
    let shared = Shared {
        out: Mutex::new(Lines(sent, Vec::new())),
        waiting: Mutex::new(HashMap::from([owed(1, 1, true), owed(2, 2, false)])),
        hears_changes: AtomicBool::new(false),
    };
    let (here, there) = UnixStream::pair().unwrap();
    drop(there);
    listen(&shared, here, 1);
    let answer = from.recv_timeout(SOON).unwrap();
    assert_eq!((&answer["id"], &answer["error"]["code"]), (&json!(1), &json!(-32603)));
    assert!(shared.take(2).is_some(), "the newer link still owes it");
}

#[test]
fn without_the_app_the_tools_are_listed_and_only_an_order_starts_it() {
    let (here, there) = UnixStream::pair().unwrap();
    let mut agent = Agent::new(
        "relay-away",
        Stage {
            starts: Mutex::new(vec![here]),
            ..Stage::default()
        },
        &[],
    );
    agent.says(&json!({"id": 1, "method": "tools/list"}));
    assert_eq!(
        agent.hears()["result"]["tools"].as_array().unwrap().len(),
        catalog::all()
            .filter(|tool| !matches!(tool.group, Group::Browser | Group::Mac))
            .count(),
        "without the groups that are switched off"
    );
    agent.calls(2, "workspaces");
    assert!(text(&agent.hears()).contains("not running"));
    agent.calls(3, "start_thread");
    let mut app = greeted(there);
    let asked: Asked = read_line(&mut app).unwrap().unwrap();
    assert!(matches!(asked.what, What::Call { name, .. } if name == "start_thread"));
}

#[test]
fn an_agent_that_is_switched_off_gets_nothing() {
    let mut agent = Agent::new("relay-off", Stage::default(), &["claude"]);
    agent.says(&json!({"id": 1, "method": "tools/list"}));
    assert_eq!(agent.hears()["result"]["tools"], json!([]));
    agent.calls(2, "workspaces");
    assert!(text(&agent.hears()).contains("no longer available"));
}

#[test]
fn an_agent_hears_as_it_greets_what_is_connected_for_it_and_later_that_this_changed() {
    let (here, there) = UnixStream::pair().unwrap();
    let mut agent = Agent::new(
        "relay-known",
        Stage {
            runs: Mutex::new(vec![here]),
            ..Stage::default()
        },
        &[],
    );
    agent.says(&json!({"id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}));
    let mut app = greeted(there);
    let asked: Asked = read_line(&mut app).unwrap().unwrap();
    assert_eq!(asked.what, What::Tools);
    let known = "Connected: Notes.";
    let tools = || Answer::Tools(catalog::all().map(|tool| tool.listed_knowing(Some(known))).collect());
    let id = asked.id;
    write_line(app.get_mut(), &Told { id, answer: tools() }).unwrap();
    let greeting = agent.hears();
    let told = greeting["result"]["instructions"].as_str().unwrap();
    assert!(told.ends_with(known), "{told}");
    let changed = Told {
        id: CHANGED,
        answer: Answer::Tools(Vec::new()),
    };
    write_line(app.get_mut(), &changed).unwrap();
    assert_eq!(agent.hears()["method"], "notifications/tools/list_changed");
}

#[test]
fn an_agent_is_greeted_while_the_app_is_not_there_or_ends_before_it_answers() {
    let (here, there) = UnixStream::pair().unwrap();
    let mut agent = Agent::new(
        "relay-greeted",
        Stage {
            runs: Mutex::new(vec![here]),
            ..Stage::default()
        },
        &[],
    );
    for (id, app) in [(1, Some(there)), (2, None)] {
        agent.says(&json!({"id": id, "method": "initialize", "params": {}}));
        if let Some(app) = app {
            drop(greeted(app));
        }
        let greeting = agent.hears();
        assert_eq!(greeting["id"], id);
        assert!(greeting["result"]["instructions"].is_string(), "{greeting}");
    }
}
