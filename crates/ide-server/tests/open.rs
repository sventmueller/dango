//! What a newer client says harms no connection (docs/phase-32.md, E482), and who sent and trusted is the server's word
//! (E485).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test support: a failure is the test's report"
)]

use std::io::{BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use ide_server::{Client, Hub};
use ide_session::{AgentPath, Command, Launch, Prompt, Reply as SessionReply, UserChoices};
use ide_thread::actor::{self, Actor};
use ide_thread::{EntryKind, Lane};
use ide_wire::{Call, ClientKind, Endpoint, Event, NewWorkspace, Reply, refusal};
use serde_json::{Value, json};

const WAIT: Duration = Duration::from_secs(10);

fn server(name: &str) -> (ide_core::testing::Scratch, Endpoint) {
    let dir = ide_core::testing::Scratch::new(name);
    let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    ide_server::serve(endpoint.listen().unwrap(), Hub::new("9.9.9", |_| {})).unwrap();
    (dir, endpoint)
}

/// A client made of JSON, as one of a newer version.
struct Raw {
    stream: UnixStream,
    reader: BufReader<UnixStream>,
    next: i64,
}

impl Raw {
    fn greeted(endpoint: &Endpoint) -> Raw {
        let stream = endpoint.connect().unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let reader = BufReader::new(stream.try_clone().unwrap());
        let mut raw = Raw {
            stream,
            reader,
            next: 0,
        };
        let hello = json!({"kind": {"watch": {"size": 45}}, "version": "9", "protocols": {"oldest": 1, "newest": 99},
            "capabilities": ["holograms"], "wrist": "left"});
        let welcome = raw.ask("connection/hello", &hello).unwrap();
        assert_eq!(welcome["protocol"], ide_wire::PROTOCOL);
        raw
    }

    /// The server's result of `method` with `params`, or its error, whatever comes in between.
    fn ask(&mut self, method: &str, params: &Value) -> Result<Value, Value> {
        self.next += 1;
        let body = json!({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params}).to_string();
        let frame = ide_process::framing::frame(body.as_bytes());
        self.stream.write_all(&frame).unwrap();
        loop {
            let body = ide_process::framing::read(&mut self.reader).unwrap().unwrap();
            let mut answer: Value = serde_json::from_slice(&body).unwrap();
            if answer["id"] == self.next {
                return match answer.get("error") {
                    Some(error) => Err(error.clone()),
                    None => Ok(answer["result"].take()),
                };
            }
        }
    }
}

#[test]
fn a_client_of_a_newer_kind_is_listed_and_hears_unknown_from_malformed() {
    let (_dir, endpoint) = server("srv-open");
    let mut watch = Raw::greeted(&endpoint);
    let dance = json!({"id": "c", "sent": 1.0, "action": {"dance": {"session": "a"}}});
    let cases = [
        ("holograms/show", json!({"at": 1}), refusal::UNKNOWN),
        ("session/dance", json!({}), refusal::UNKNOWN),
        ("session/end", json!({"session": "seven"}), refusal::MALFORMED),
        ("phone/dance", json!({}), refusal::UNKNOWN),
        ("phone/thread", json!({"session": 7}), refusal::MALFORMED),
        ("phone/command", dance, ide_companion::wire::UNKNOWN_COMMAND),
        ("agent/dance", json!({"session": 7}), refusal::UNKNOWN),
        ("session/state", json!({}), refusal::MALFORMED),
        (
            "connection/hello",
            json!({"kind": "mac", "protocols": "six"}),
            refusal::BAD_HELLO,
        ),
    ];
    for (method, params, code) in cases {
        let error = watch.ask(method, &params).unwrap_err();
        assert_eq!(error["data"]["code"], code, "{method} {params}: {error}");
        assert_ne!(error["data"]["passing"], true, "{method} {params}: {error}");
    }
    let status = watch.ask("server/status", &json!({})).expect("the connection goes on");
    let clients = status["clients"].as_array().unwrap();
    assert_eq!(clients.len(), 1, "{status}");
    assert_eq!(clients[0]["kind"], json!({"watch": {"size": 45}}), "{status}");
}

#[test]
fn the_hello_of_any_protocol_and_its_refusal_keep_their_form() {
    let (_dir, endpoint) = server("srv-hello");
    for (oldest, newest) in [(90, 99), (1, 2)] {
        let mut stream = endpoint.connect().unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let body = format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"connection/hello","params":{{"protocols":{{"oldest":{oldest},"newest":{newest}}},"mood":"good"}}}}"#
        );
        write!(stream, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        let mut reader = BufReader::new(stream);
        let refused = ide_process::framing::read(&mut reader).unwrap().unwrap();
        let mut refused: Value = serde_json::from_slice(&refused).unwrap();
        assert!(refused["error"]["message"].take().is_string());
        let protocols = json!({"oldest": ide_wire::OLDEST_PROTOCOL, "newest": ide_wire::PROTOCOL});
        let error =
            json!({"code": -32000, "message": null, "data": {"code": "no_common_protocol", "protocols": protocols}});
        assert_eq!(refused, json!({"jsonrpc": "2.0", "id": 1, "error": error}));
        assert!(
            ide_process::framing::read(&mut reader).unwrap().is_none(),
            "the connection ends"
        );
    }
}

#[test]
fn a_tab_of_a_newer_kind_is_refused_rather_than_kept_as_another() {
    let (dir, endpoint) = server("srv-open-tab");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let workspace = trusted(&client, dir.path());
    let mut watch = Raw::greeted(&endpoint);
    let tab = json!({"workspace": workspace, "kind": "hologram", "title": "t"});
    assert!(watch.ask("tab/register", &tab).is_err());
    let lists = client.tabs(None, WAIT).unwrap();
    assert!(lists.iter().all(|list| list.tabs.is_empty()), "{lists:?}");
}

/// The id of a workspace of a folder in `dir` that `client` trusts as it makes it.
fn trusted(client: &Client, dir: &Path) -> String {
    let new = NewWorkspace {
        folder: dir.canonicalize().unwrap(),
        name: None,
        make_folder: false,
        trust: true,
    };
    match client.call(Call::CreateWorkspace(new), WAIT).unwrap() {
        Reply::Workspace(entry) => {
            assert_eq!(entry.trusted_by, entry.trusted.then(|| Actor::of(actor::LOCAL)));
            entry.id
        }
        other => panic!("not made: {other:?}"),
    }
}

/// A `claude` that answers `initialize` and then reads on without answering.
fn claude(dir: &Path) -> Launch {
    let init = r#"{"type":"control_response","response":{"subtype":"success","request_id":"req-1","response":{"commands":[],"models":[],"account":{},"output_style":"default"}}}"#;
    std::fs::write(dir.join("init.json"), format!("{init}\n")).unwrap();
    let script = dir.join("claude");
    let body = format!(
        "#!/bin/sh\nread -r init\ncat \"{}\"\ncat > /dev/null\n",
        dir.join("init.json").display()
    );
    std::fs::write(&script, body).unwrap();
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let env = vec![("PATH".to_string(), "/usr/bin:/bin".to_string())];
    let mut launch = Launch::new(AgentPath::claude(script), dir, env, UserChoices::default());
    launch.trusted = true;
    launch
}

#[test]
fn a_prompt_is_put_down_to_the_connection_it_came_over_whoever_it_names() {
    let (dir, endpoint) = server("srv-actor");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let launch = claude(dir.path()).portable().unwrap();
    let started = client.start_once("start", &launch, WAIT);
    let ide_server::SessionOutcome::Answered(Ok(session)) = started else {
        panic!("not started: {started:?}");
    };
    let (tell, fed) = mpsc::channel();
    client.on_event(move |event| {
        if matches!(event, Some(Event::SessionFed { .. })) {
            let _ = tell.send(());
        }
    });
    let ask = |once: &str, command: &Command| match client.command_once(session, once, command, WAIT) {
        ide_server::SessionOutcome::Answered(reply) => reply,
        other => panic!("{command:?}: {other:?}"),
    };
    assert!(matches!(
        ask("feed", &Command::Open("tab".into())),
        SessionReply::Opened(Some(_))
    ));
    let mut prompt = Prompt::new("hello");
    prompt.message.actor = Some(Actor {
        device: Some("somebody else's".into()),
        ..Actor::of(actor::PHONE)
    });
    assert!(matches!(ask("p-1", &Command::Send(prompt)), SessionReply::Sent(Ok(_))));
    let sent_by = loop {
        let SessionReply::Thread(thread) = ask_thread(&client, session) else {
            panic!("the session has a thread");
        };
        let found = (thread.entries(&Lane::Main).iter()).find_map(|entry| match &entry.kind {
            EntryKind::UserMessage(message) => Some(message.actor.clone()),
            _ => None,
        });
        if let Some(actor) = found {
            break actor;
        }
        fed.recv_timeout(WAIT).expect("the message shows");
    };
    assert_eq!(sent_by, Some(Actor::of(actor::LOCAL)));
}

fn ask_thread(client: &Client, session: u64) -> SessionReply {
    let call = Call::Session {
        id: session,
        command: ide_wire::Content::of(&Command::Thread).unwrap(),
        once: None,
    };
    match client.call(call, WAIT).unwrap() {
        Reply::Answer(Some(answer)) => answer.read().unwrap(),
        other => panic!("no thread: {other:?}"),
    }
}
