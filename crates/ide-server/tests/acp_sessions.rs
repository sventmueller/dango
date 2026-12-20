//! An ACP agent's session in the server (E291): the launch the app resolved crosses as data, the server starts the
//! agent, and a client reads its id and settings and ends it.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test support: a failure is the test's report"
)]

use std::time::{Duration, Instant};

use ide_server::{Client, Hub};
use ide_session::{AgentPath, Command, HandleCall, HandleReply, Launch, Reply as SessionReply, UserChoices};
use ide_wire::{Call, ClientKind, Content, Endpoint, Reply};

const WAIT: Duration = Duration::from_secs(10);

fn server(name: &str) -> (ide_core::testing::Scratch, Endpoint) {
    let dir = ide_core::testing::Scratch::new(name);
    let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let hub = Hub::new("9.9.9", |_| {});
    ide_server::serve(endpoint.listen().unwrap(), hub).unwrap();
    (dir, endpoint)
}

fn answer<T: serde::de::DeserializeOwned>(reply: Reply) -> Option<T> {
    match reply {
        Reply::Answer(text) => text.map(|text| text.read().unwrap()),
        other => panic!("no answer: {other:?}"),
    }
}

/// The stand-in agent's launch in `dir`, as the app resolves an ACP preset, with an MCP server it would hand over.
fn acp(dir: &std::path::Path) -> Launch {
    let mut agent = ide_acp::Launch::new(
        "acp-test-agent",
        "Test Agent",
        env!("CARGO_BIN_EXE_server-agent-stand-in"),
        vec!["basic".into()],
        vec![("PATH".to_string(), "/usr/bin:/bin".to_string())],
        dir,
    );
    agent.trusted = true;
    agent.mcp_servers = vec![ide_acp::mcp::McpServerSpec {
        name: "docs".into(),
        transport: ide_acp::mcp::McpTransport::Http,
        command: String::new(),
        args: Vec::new(),
        url: "http://127.0.0.1:9/mcp".into(),
        env: Vec::new(),
        headers: Vec::new(),
        origin: ide_acp::mcp::McpOrigin::User,
        enabled: true,
    }];
    let mut launch = Launch::new(AgentPath::Acp(Box::new(agent)), dir, Vec::new(), UserChoices::default());
    launch.trusted = true;
    launch
}

fn handle(client: &Client, id: u64, call: &HandleCall) -> Option<HandleReply> {
    let call = Content::of(call).unwrap();
    answer(client.call(Call::SessionHandle { id, call, once: None }, WAIT).unwrap())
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
fn an_acp_agent_runs_in_the_server_and_a_client_reads_its_session() {
    let (dir, endpoint) = server("srv-acp");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let launch = Content::of(&acp(dir.path()).portable().expect("an ACP agent crosses")).unwrap();
    let start = Call::StartSession {
        launch,
        once: "start-1".into(),
    };
    let Ok(Reply::Started { session }) = client.call(start, WAIT) else {
        panic!("the agent starts");
    };
    assert!(session > ide_wire::SERVER_SESSIONS);

    let deadline = Instant::now() + WAIT;
    let mut id = None;
    while Instant::now() < deadline && id.is_none() {
        if let Some(HandleReply::Text(Some(text))) = handle(&client, session, &HandleCall::SessionId) {
            id = Some(text);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(id.as_deref(), Some(ide_acp::test_agent::SESSION));
    let Some(SessionReply::State(state)) = command(&client, session, &Command::State) else {
        panic!("the session answers with its state");
    };
    assert_eq!(state.kind, ide_session::PathKind::Acp);
    assert!(!state.ended);

    assert_eq!(
        client.call(Call::EndSession { id: session }, WAIT).unwrap(),
        Reply::Done
    );
    assert!(gone(&client, session, &Command::State));
}

#[test]
fn an_acp_agent_whose_program_is_missing_says_so() {
    let (dir, endpoint) = server("srv-acp-missing");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let mut launch = acp(dir.path());
    if let AgentPath::Acp(agent) = &mut launch.path {
        agent.program = dir.path().join("nowhere");
    }
    let launch = Content::of(&launch.portable().unwrap()).unwrap();
    let start = Call::StartSession {
        launch,
        once: "start-1".into(),
    };
    let Err(ide_server::CallError::Refused(why)) = client.call(start, WAIT) else {
        panic!("a missing program starts nothing");
    };
    assert!(why.is(ide_wire::refusal::NOT_STARTED), "{why:?}");
    assert!(why.reason.contains("nowhere"), "it names the program: {why:?}");
}
