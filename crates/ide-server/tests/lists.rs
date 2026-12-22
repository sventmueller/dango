//! The lists of terminals, sessions and devices rise by a revision with every change, and clients hear of one once until
//! a client asks for the list again.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test support: a failure is the test's report"
)]

use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use ide_server::{Client, Hub, SessionOutcome};
use ide_session::{AgentPath, Command, Launch, Prompt, UserChoices};
use ide_wire::{
    Call, ClientKind, DeviceKind, Endpoint, Event, Listen, NetworkSettings, Reply, TerminalList, TerminalProgram,
    TerminalSpec,
};

const WAIT: Duration = Duration::from_secs(10);

/// A server and a client of it with what it hears.
struct World {
    dir: ide_core::testing::Scratch,
    hub: std::sync::Arc<Hub>,
    client: Client,
    heard: Receiver<Event>,
}

impl World {
    fn new(name: &str) -> World {
        let dir = ide_core::testing::Scratch::new(name);
        let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        let hub = Hub::new("9.9.9", |_| {});
        hub.network().place(dir.path().join("net"));
        ide_server::serve(endpoint.listen().unwrap(), std::sync::Arc::clone(&hub)).unwrap();
        let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
        let (tell, heard) = mpsc::channel();
        client.on_event(move |event| {
            if let Some(event) = event {
                let _ = tell.send(event);
            }
        });
        World {
            dir,
            hub,
            client,
            heard,
        }
    }

    /// The next news of a list, past every other event.
    fn news(&self) -> Event {
        loop {
            let event = self.heard.recv_timeout(WAIT).unwrap();
            if is_news(&event) {
                return event;
            }
        }
    }

    /// The news of lists that came before the answer to a call made now.
    fn news_until_now(&self) -> Vec<Event> {
        self.client.call(Call::Status, WAIT).unwrap();
        self.heard.try_iter().filter(is_news).collect()
    }

    fn terminals(&self) -> TerminalList {
        match self.client.call(Call::Terminals, WAIT).unwrap() {
            Reply::Terminals(list) => list,
            other => panic!("no list: {other:?}"),
        }
    }

    fn open(&self, once: &str) -> u64 {
        match self.client.open_terminal(once, cat(self.dir.path()), WAIT) {
            SessionOutcome::Answered(opened) => opened.id,
            other => panic!("no terminal: {other:?}"),
        }
    }
}

fn is_news(event: &Event) -> bool {
    matches!(
        event,
        Event::TerminalsChanged { .. } | Event::SessionsChanged { .. } | Event::DevicesChanged { .. }
    )
}

fn cat(dir: &Path) -> TerminalSpec {
    TerminalSpec {
        program: TerminalProgram::Command {
            program: "/bin/cat".into(),
            args: Vec::new(),
        },
        cwd: dir.to_path_buf(),
        columns: 80,
        rows: 24,
        env: vec![("PATH".into(), "/usr/bin:/bin".into())],
        shell_integration: false,
        ssh_integration: false,
        scrollback: 100,
        name: None,
    }
}

#[test]
fn a_terminal_that_opens_or_ends_is_news_once_until_the_list_is_asked_for() {
    let world = World::new("srv-lists-terminals");
    let first = world.open("t-1");
    let Event::TerminalsChanged { revision } = world.news() else {
        panic!("the news of terminals");
    };
    let second = world.open("t-2");
    let list = world.terminals();
    assert!(list.revision > revision, "the second terminal changed the list as well");
    assert_eq!(
        list.terminals.iter().map(|terminal| terminal.id).collect::<Vec<_>>(),
        [first, second]
    );

    for id in [first, second] {
        world.client.call(Call::CloseTerminal { id }, WAIT).unwrap();
    }
    let Event::TerminalsChanged { revision } = world.news() else {
        panic!("the news of terminals");
    };
    assert!(revision > list.revision);
    let emptied = world.terminals();
    assert!(emptied.terminals.is_empty() && emptied.revision > revision);
    assert_eq!(world.terminals().revision, emptied.revision, "asking changes nothing");
}

/// A `claude` that answers the first prompt in `pieces` pieces and the end of the turn.
fn streaming(dir: &Path, pieces: usize) -> Launch {
    use std::fmt::Write as _;
    let mut answer = String::new();
    for event in [
        serde_json::json!({"type": "message_start", "message": {"id": "m", "type": "message", "role": "assistant",
            "content": []}}),
        serde_json::json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
    ] {
        let begun = serde_json::json!({"type": "stream_event", "session_id": "s-1", "event": event});
        writeln!(answer, "{begun}").unwrap();
    }
    for n in 0..pieces {
        let piece = serde_json::json!({"type": "stream_event", "session_id": "s-1", "event": {
            "type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": format!("word {n} ")}}});
        writeln!(answer, "{piece}").unwrap();
    }
    let end = serde_json::json!({"type": "result", "subtype": "success", "session_id": "s-1", "is_error": false});
    writeln!(answer, "{end}").unwrap();
    let init = serde_json::json!({"type": "control_response", "response": {"subtype": "success",
        "request_id": "req-1", "response": {"commands": [], "models": [], "account": {}, "output_style": "default"}}});
    std::fs::write(dir.join("init.json"), format!("{init}\n")).unwrap();
    std::fs::write(dir.join("answer.json"), answer).unwrap();
    let script = dir.join("claude");
    let body = format!(
        r#"#!/bin/sh
read -r init
cat "{0}/init.json"
while IFS= read -r line; do
  case "$line" in *'"type":"user"'*)
    id=${{line##*'"uuid":"'}}
    printf '{{"type":"command_lifecycle","command_uuid":"%s","state":"started"}}\n' "${{id%%'"'*}}"
    cat "{0}/answer.json"
  esac
done
"#,
        dir.display()
    );
    std::fs::write(&script, body).unwrap();
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let env = vec![("PATH".to_string(), "/usr/bin:/bin".to_string())];
    let mut launch = Launch::new(AgentPath::claude(script), dir, env, UserChoices::default());
    launch.trusted = true;
    launch
}

#[test]
fn a_session_that_streams_is_fed_and_the_list_of_sessions_stays_as_it_is() {
    let world = World::new("srv-lists-sessions");
    let launch = streaming(world.dir.path(), 500).portable().unwrap();
    let SessionOutcome::Answered(Ok(session)) = world.client.start_once("s-1", &launch, WAIT) else {
        panic!("the agent starts");
    };
    assert!(matches!(world.news(), Event::SessionsChanged { .. }));
    let open = world
        .client
        .command_once(session, "o-1", &Command::Open("tab".into()), WAIT);
    assert!(matches!(open, SessionOutcome::Answered(_)));
    let before = world.client.session_list(WAIT).unwrap();
    assert_eq!(before.sessions.len(), 1);

    let send = Command::Send(Prompt::new("tell"));
    assert!(matches!(
        world.client.command_once(session, "p-1", &send, WAIT),
        SessionOutcome::Answered(_)
    ));
    let mut asks = 0;
    loop {
        // Reading the thread keeps the news of the feed coming.
        let thread = world.client.command_once(session, "", &Command::Thread, WAIT);
        let SessionOutcome::Answered(ide_session::Reply::Thread(thread)) = thread else {
            panic!("the thread: {thread:?}");
        };
        let text = serde_json::to_string(&*thread).unwrap();
        asks += 1;
        if text.contains("word 499") {
            break;
        }
        assert!(asks < 10_000, "the answer does not end");
        let _ = world.heard.recv_timeout(Duration::from_millis(20));
    }
    let after = world.client.session_list(WAIT).unwrap();
    assert_eq!(
        after.revision - before.revision,
        u64::from(after.sessions != before.sessions),
        "500 pieces change the list at most once, as the agent names its conversation"
    );

    let end = Call::EndSession { id: session };
    world.client.call(end, WAIT).unwrap();
    let ended = world.client.session_list(WAIT).unwrap();
    assert!(ended.sessions.is_empty() && ended.revision > after.revision);
}

#[test]
fn a_device_that_pairs_or_is_revoked_is_news_to_the_clients_that_may_list_devices() {
    let world = World::new("srv-lists-devices");
    let free = NetworkSettings {
        listen: Listen::Automatic,
        port: 0,
        local_network: false,
    };
    world.client.call(Call::SetNetwork(free), WAIT).unwrap();
    world.hub.network().start(&world.hub);
    let public = ide_server::net::KeyPair::new().unwrap().public().to_text();
    let enroll = Call::EnrollDevice {
        name: "iPhone".into(),
        public,
        kind: DeviceKind::Phone,
        replaces: Vec::new(),
        allowed: None,
    };
    let Reply::Enrolled(enrolled) = world.client.call(enroll, WAIT).unwrap() else {
        panic!("a device");
    };
    assert_eq!(world.news_until_now(), [Event::DevicesChanged { revision: 1 }]);
    let Reply::Devices(list) = world.client.call(Call::Devices, WAIT).unwrap() else {
        panic!("the list of devices");
    };
    assert_eq!((list.revision, list.devices.len()), (1, 1));
    let revoke = Call::RevokeDevice { id: enrolled.device };
    assert_eq!(world.client.call(revoke, WAIT).unwrap(), Reply::Done);
    assert_eq!(world.news_until_now(), [Event::DevicesChanged { revision: 2 }]);
}
