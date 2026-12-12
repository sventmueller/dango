//! Agent sessions the server runs: started and followed by a client, kept when the client goes, ended on request.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test support: a failure is the test's report"
)]

use std::path::Path;
use std::time::{Duration, Instant};

use ide_server::{Client, Hub};
use ide_session::{
    AgentPath, Batch, Command, HandleCall, HandleReply, Launch, LaunchError, Reply as SessionReply, UserChoices,
};
use ide_wire::{Call, ClientKind, Endpoint, Reply};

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

fn answer<T: serde::de::DeserializeOwned>(reply: Reply) -> Option<T> {
    match reply {
        Reply::Answer(text) => text.map(|text| serde_json::from_str(&text).unwrap()),
        other => panic!("no answer: {other:?}"),
    }
}

fn start(client: &Client, launch: &Launch) -> Result<u64, LaunchError> {
    let launch = serde_json::to_string(&launch.portable().unwrap()).unwrap();
    answer(client.call(Call::StartSession(launch), WAIT).unwrap()).unwrap()
}

fn command(client: &Client, id: u64, command: &Command) -> Option<SessionReply> {
    let command = serde_json::to_string(command).unwrap();
    answer(client.call(Call::Session { id, command }, WAIT).unwrap())
}

fn sessions(client: &Client) -> Vec<u64> {
    match client.call(Call::Sessions, WAIT).unwrap() {
        Reply::Sessions(ids) => ids,
        other => panic!("no sessions: {other:?}"),
    }
}

#[test]
fn a_session_outlives_its_client_until_one_ends_it() {
    let (dir, endpoint) = server("srv-agents");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let session = start(&client, &claude(dir.path())).unwrap();
    assert!(session > ide_wire::SERVER_SESSIONS);
    let Some(SessionReply::Subscribed {
        subscriber: Some(subscriber),
        ..
    }) = command(&client, session, &Command::Subscribe)
    else {
        panic!("a running session takes a subscriber");
    };
    let Some(SessionReply::Batch(Some(batch))) = command(&client, session, &Command::Take(subscriber)) else {
        panic!("the first batch is there");
    };
    let batch: Batch = batch;
    assert!(batch.is_redraw());

    let call = serde_json::to_string(&HandleCall::IsEnded).unwrap();
    let ended: Option<HandleReply> = answer(client.call(Call::SessionHandle { id: session, call }, WAIT).unwrap());
    assert_eq!(ended, Some(HandleReply::Flag(false)));
    drop(client);

    let again = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline && sessions(&again) != [session] {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(sessions(&again), [session]);
    assert!(matches!(
        command(&again, session, &Command::Subscribe),
        Some(SessionReply::Subscribed {
            subscriber: Some(_),
            ..
        })
    ));
    assert_eq!(again.call(Call::EndSession { id: session }, WAIT).unwrap(), Reply::Done);
    assert!(sessions(&again).is_empty());
    assert!(command(&again, session, &Command::State).is_none());
}

#[test]
fn a_launch_whose_program_is_missing_says_so() {
    let (dir, endpoint) = server("srv-miss");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let mut launch = claude(dir.path());
    launch.path = AgentPath::claude(dir.path().join("nowhere"));
    assert!(start(&client, &launch).is_err());
}
