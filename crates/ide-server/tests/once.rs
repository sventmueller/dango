//! What a Mac client sends under ids of its own runs once (docs/phase-29.md, E424, E428), the sessions come in one
//! list, a sign of life names the server's instance, and a call the server cannot read is answered as such (E434).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test support: a failure is the test's report"
)]

use std::io::{BufReader, Write};
use std::path::Path;
use std::time::Duration;

use ide_server::{Client, Hub, SessionOutcome};
use ide_session::{AgentPath, Command, Launch, Prompt, Reply as SessionReply, UserChoices};
use ide_wire::{Call, ClientKind, Endpoint, Hello, Message, Reply};

const WAIT: Duration = Duration::from_secs(10);

fn server(name: &str) -> (ide_core::testing::Scratch, Endpoint) {
    let dir = ide_core::testing::Scratch::new(name);
    let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let hub = Hub::new("9.9.9", |_| {});
    ide_server::serve(endpoint.listen().unwrap(), hub).unwrap();
    (dir, endpoint)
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

fn answered<T: std::fmt::Debug>(outcome: SessionOutcome<T>) -> T {
    match outcome {
        SessionOutcome::Answered(answer) => answer,
        other => panic!("no answer: {other:?}"),
    }
}

#[test]
fn a_start_and_a_prompt_sent_twice_under_one_id_run_once() {
    let (dir, endpoint) = server("srv-once");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    assert!(client.keeps_ids());
    let launch = claude(dir.path()).portable().unwrap();
    let session = answered(client.start_once("start-1", &launch, WAIT)).unwrap();
    let again = answered(client.start_once("start-1", &launch, WAIT)).unwrap();
    assert_eq!(again, session, "a repeated start joins the first");
    let listed = client.session_list(WAIT).unwrap();
    assert_eq!(listed.iter().map(|entry| entry.id).collect::<Vec<_>>(), [session]);
    assert!(!listed[0].parked);

    let send = Command::Send(Prompt::new("hello"));
    let SessionReply::Sent(Ok(turn)) = answered(client.command_once(session, "p-1", &send, WAIT)) else {
        panic!("the prompt is taken");
    };
    let SessionReply::Sent(Ok(repeated)) = answered(client.command_once(session, "p-1", &send, WAIT)) else {
        panic!("the repeat hears the first answer");
    };
    assert_eq!(repeated, turn);
    let SessionReply::Sent(Ok(next)) = answered(client.command_once(session, "p-2", &send, WAIT)) else {
        panic!("another id is another prompt");
    };
    assert_eq!(
        next.get(),
        turn.get() + 1,
        "the repeat did not queue a prompt of its own"
    );
    let SessionReply::Delivery(_) = answered(client.command_once(session, "d", &Command::Delivery(turn), WAIT)) else {
        panic!("where the prompt stands is told");
    };

    let subscribe = Command::SubscribeAs("tab-1".into());
    let SessionReply::Subscribed {
        subscriber: Some(first),
        ..
    } = answered(client.command_once(session, "s-1", &subscribe, WAIT))
    else {
        panic!("a running session takes a subscriber");
    };
    let SessionReply::Subscribed {
        subscriber: Some(second),
        ..
    } = answered(client.command_once(session, "s-2", &subscribe, WAIT))
    else {
        panic!("the key finds its subscriber");
    };
    assert_eq!(first, second);
    let SessionReply::Marked(Some(marked)) =
        answered(client.command_once(session, "t", &Command::TakeMarked(first), WAIT))
    else {
        panic!("the feed answers with where it stands");
    };
    let mut mirror = ide_session::Mirror::default();
    assert!(mirror.lay(*marked).is_ok(), "the first batch is the whole thread");

    assert!(
        matches!(
            client.command_once(session + 1, "x", &Command::State, WAIT),
            SessionOutcome::Absent
        ),
        "a session the server does not run is absent, not unanswered"
    );
}

#[test]
fn a_sign_of_life_names_the_instance_and_a_call_the_server_cannot_read_is_answered() {
    let (_dir, endpoint) = server("srv-ping");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    assert_eq!(client.ping(WAIT).unwrap(), client.welcome().instance);
    assert!(client.session_list(WAIT).unwrap().is_empty());

    let mut stream = endpoint.connect().unwrap();
    let hello = Message::Call {
        id: 1,
        call: Call::Hello(Hello::new(ClientKind::Mac, "1")),
    };
    stream.write_all(&hello.to_frame()).unwrap();
    let future = br#"{"type":"call","id":2,"call":{"call":"from_the_future"}}"#;
    stream.write_all(&ide_process::framing::frame(future)).unwrap();
    stream
        .write_all(
            &Message::Call {
                id: 3,
                call: Call::Ping,
            }
            .to_frame(),
        )
        .unwrap();
    let mut reader = BufReader::new(stream);
    let mut read = || loop {
        let body = ide_process::framing::read(&mut reader).unwrap().unwrap();
        let message = Message::from_body(&body).unwrap();
        if matches!(message, Message::Reply { .. }) {
            break message;
        }
    };
    assert!(matches!(
        read(),
        Message::Reply {
            id: 1,
            reply: Reply::Welcome(_)
        }
    ));
    assert!(matches!(
        read(),
        Message::Reply {
            id: 2,
            reply: Reply::Malformed { .. }
        }
    ));
    assert!(
        matches!(
            read(),
            Message::Reply {
                id: 3,
                reply: Reply::Pong { .. }
            }
        ),
        "the connection goes on"
    );
}
