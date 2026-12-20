//! Agent sessions the server runs: started and followed by a client, kept when the client goes, ended on request.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test support: a failure is the test's report"
)]

use std::path::Path;
use std::time::Duration;

use ide_server::{Client, Hub};
use ide_session::{
    AgentPath, Command, HandleCall, HandleReply, Launch, LaunchError, Reply as SessionReply, UserChoices,
};
use ide_wire::{Call, ClientKind, Content, Endpoint, Reply};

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
        Reply::Answer(text) => text.map(|text| text.read().unwrap()),
        other => panic!("no answer: {other:?}"),
    }
}

fn start(client: &Client, launch: &Launch) -> Result<u64, LaunchError> {
    let key = format!("start-{}", ide_thread::ThreadId::new());
    match client.start_once(&key, &launch.portable().unwrap(), WAIT) {
        ide_server::SessionOutcome::Answered(started) => started,
        other => panic!("no answer: {other:?}"),
    }
}

fn command(client: &Client, id: u64, command: &Command) -> Option<SessionReply> {
    let command = Content::of(command).unwrap();
    answer(
        client
            .call(
                Call::Session {
                    id,
                    command,
                    once: None,
                },
                WAIT,
            )
            .unwrap(),
    )
}

fn sessions(client: &Client) -> Vec<u64> {
    (client.session_list(WAIT).unwrap().sessions.into_iter())
        .map(|entry| entry.id)
        .collect()
}

/// Whether the server answers `command` with the session being gone.
fn gone(client: &Client, id: u64, command: &Command) -> bool {
    let command = Content::of(command).unwrap();
    let call = Call::Session {
        id,
        command,
        once: None,
    };
    matches!(client.call(call, WAIT), Err(ide_server::CallError::Refused(why)) if why.is(ide_wire::refusal::GONE))
}

#[test]
fn a_session_outlives_its_client_until_one_ends_it() {
    let (dir, endpoint) = server("srv-agents");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let session = start(&client, &claude(dir.path())).unwrap();
    assert!(session > ide_wire::SERVER_SESSIONS);
    let Some(SessionReply::Opened(Some(opened))) = command(&client, session, &Command::Open("tab".into())) else {
        panic!("a running session opens a feed");
    };
    let mut mirror = ide_session::Mirror::default();
    assert!(
        mirror.lay(opened.first).unwrap().is_redraw(),
        "the first batch is there"
    );

    let call = Content::of(&HandleCall::IsEnded).unwrap();
    let ended: Option<HandleReply> = answer(
        client
            .call(
                Call::SessionHandle {
                    id: session,
                    call,
                    once: None,
                },
                WAIT,
            )
            .unwrap(),
    );
    assert_eq!(ended, Some(HandleReply::Flag(false)));
    drop(client);

    let again = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    assert_eq!(sessions(&again), [session]);
    assert!(matches!(
        command(&again, session, &Command::Open("again".into())),
        Some(SessionReply::Opened(Some(_)))
    ));
    assert_eq!(again.call(Call::EndSession { id: session }, WAIT).unwrap(), Reply::Done);
    assert!(sessions(&again).is_empty());
    assert!(gone(&again, session, &Command::State));
}

#[test]
fn a_name_for_a_session_is_refused_once_the_list_moved_on() {
    let (dir, endpoint) = server("srv-name");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let session = start(&client, &claude(dir.path())).unwrap();
    let list = client.session_list(WAIT).unwrap();
    assert!(list.sessions.iter().any(|entry| entry.id == session));
    let title = "Garden".to_owned();
    let revision = list.revision + 1;
    let rename = HandleCall::Act(ide_session::manage::ActCall::Rename { title, revision });
    let call = Call::SessionHandle {
        id: session,
        call: Content::of(&rename).unwrap(),
        once: Some("n-1".into()),
    };
    let Err(ide_server::CallError::Refused(why)) = client.call(call, WAIT) else {
        panic!("a name given for another list is taken");
    };
    assert!(why.is(ide_wire::refusal::OUTDATED), "{why:?}");
}

#[test]
fn a_launch_whose_program_is_missing_says_so() {
    let (dir, endpoint) = server("srv-miss");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let mut launch = claude(dir.path());
    launch.path = AgentPath::claude(dir.path().join("nowhere"));
    assert!(start(&client, &launch).is_err());
}
