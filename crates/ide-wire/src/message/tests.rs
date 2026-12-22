use serde_json::{Value, json};

use super::*;
use crate::capability::{ORDERS, WINDOW};
use crate::{
    Capabilities, ClientInfo, ClientKind, Earlier, Hello, OLDEST_PROTOCOL, PROTOCOL, Protocols, Reach, SessionEntry,
    Status, TerminalFront, TerminalProgram, TerminalSpec, Welcome, negotiate,
};

fn content(json: &Value) -> Content {
    Content::of(json).unwrap()
}

/// The message as JSON.
fn sent(message: &Message) -> Value {
    serde_json::from_slice(&message.to_body().unwrap()).unwrap()
}

fn came(json: &Value) -> Incoming {
    Incoming::read(json.to_string().as_bytes())
}

fn earlier(method: &str) -> Earlier {
    Earlier {
        method: method.into(),
        once: "o".into(),
    }
}

fn open() -> Call {
    Call::OpenTerminal {
        spec: spec(),
        once: "o".into(),
    }
}

fn spec() -> TerminalSpec {
    TerminalSpec {
        program: TerminalProgram::LoginShell("/bin/zsh".into()),
        cwd: "/".into(),
        columns: 80,
        rows: 24,
        env: vec![("PATH".into(), "/bin".into())],
        shell_integration: false,
        ssh_integration: false,
        scrollback: 0,
        name: None,
    }
}

const ANY: Reach = Reach::Anywhere;

/// The variants of [`Call`] that belong to the connection, the server and its terminals.
fn first_calls() -> Vec<(&'static str, Call, Reach)> {
    vec![
        ("connection/hello", Call::Hello(Hello::new(ClientKind::Phone, "1")), ANY),
        ("connection/ping", Call::Ping, ANY),
        ("connection/after", Call::After(earlier("session/start")), ANY),
        ("server/status", Call::Status, ANY),
        ("server/shutdown", Call::Shutdown, ANY),
        ("server/restart", Call::Restart { if_idle: true }, ANY),
        ("terminal/list", Call::Terminals, ANY),
        ("terminal/open", open(), ANY),
        (
            "terminal/attach",
            Call::Attach {
                id: 1,
                columns: 80,
                rows: 24,
                frames: None,
            },
            ANY,
        ),
        (
            "terminal/resize",
            Call::Resize {
                id: 1,
                columns: 80,
                rows: 24,
            },
            ANY,
        ),
        ("terminal/close", Call::CloseTerminal { id: 1 }, ANY),
    ]
}

fn session_calls() -> Vec<(&'static str, Call, Reach)> {
    vec![
        ("session/list", Call::SessionList, ANY),
        (
            "session/start",
            Call::StartSession {
                launch: content(&json!({})),
                once: "o".into(),
            },
            ANY,
        ),
        (
            "session/state",
            Call::Session {
                id: 1,
                command: content(&json!("state")),
                once: None,
            },
            ANY,
        ),
        (
            "session/conversation",
            Call::SessionHandle {
                id: 1,
                call: content(&json!("session_id")),
                once: Some("o".into()),
            },
            ANY,
        ),
        ("session/end", Call::EndSession { id: 1 }, ANY),
        (
            "orders/running",
            Call::addon(ORDERS, &json!({"method": "running"})).unwrap(),
            ANY,
        ),
    ]
}

fn tab_calls() -> Vec<(&'static str, Call, Reach)> {
    let opened = crate::NewTab {
        once: "o".into(),
        workspace: "w".into(),
        opening: crate::Opening::Terminal { spec: None },
        title: None,
        at: Some(0),
    };
    let known = crate::KnownTab {
        workspace: "w".into(),
        kind: crate::TabKind::Terminal,
        title: "t".into(),
        agent: None,
        conversation: None,
        session: None,
        terminal: Some(3),
        launch: None,
        opened_once: None,
    };
    let started = Call::StartTab {
        once: "o".into(),
        tab: "t".into(),
        launch: None,
    };
    let renamed = Call::RenameTab {
        tab: "t".into(),
        title: "x".into(),
        revision: 1,
    };
    let moved = Call::MoveTab {
        tab: "t".into(),
        to: 0,
        revision: 1,
    };
    vec![
        ("tab/list", Call::Tabs { workspace: None }, ANY),
        ("tab/open", Call::OpenTab(opened), ANY),
        ("tab/start", started, ANY),
        ("tab/close", Call::CloseTab { tab: "t".into() }, ANY),
        ("tab/rename", renamed, ANY),
        ("tab/move", moved, ANY),
        ("tab/register", Call::RegisterTab(known), ANY),
    ]
}

fn tab_call(method: &str) -> Call {
    let mut calls = tab_calls().into_iter();
    calls
        .find(|(name, ..)| *name == method)
        .map(|(_, call, _)| call)
        .unwrap()
}

fn workspace_calls() -> Vec<(&'static str, Call, Reach)> {
    let id = || "w".to_owned();
    let new = crate::NewWorkspace {
        folder: "app".into(),
        name: None,
        make_folder: false,
        trust: false,
    };
    let renamed = Call::RenameWorkspace {
        id: id(),
        name: "n".into(),
        revision: 1,
    };
    let moved = Call::MoveWorkspace {
        id: id(),
        to: 0,
        revision: 1,
    };
    let trusted = Call::TrustWorkspace {
        id: id(),
        trusted: true,
    };
    vec![
        ("workspace/list", Call::Workspaces, ANY),
        ("workspace/create", Call::CreateWorkspace(new), ANY),
        ("workspace/remove", Call::RemoveWorkspace { id: id(), stop: true }, ANY),
        ("workspace/rename", renamed, ANY),
        ("workspace/move", moved, ANY),
        ("workspace/trust", trusted, ANY),
        ("workspace/folders", Call::BrowseFolders { folder: None }, ANY),
    ]
}

fn local_calls() -> Vec<(&'static str, Call, Reach)> {
    let enrolled = Call::EnrollDevice {
        name: "x".into(),
        public: "k".into(),
        kind: crate::DeviceKind::Phone,
        replaces: Vec::new(),
        allowed: None,
    };
    let settings = crate::NetworkSettings {
        listen: crate::Listen::Automatic,
        port: 7341,
        local_network: false,
    };
    let network = Reach::Local("the network settings");
    vec![
        ("device/list", Call::Devices, Reach::Local("the list of devices")),
        ("device/code", Call::PairingCode, Reach::Local("pairing")),
        ("device/enroll", enrolled, Reach::Local("pairing")),
        (
            "device/revoke",
            Call::RevokeDevice { id: "d".into() },
            Reach::Local("revoking a device"),
        ),
        ("network/status", Call::Network, network),
        ("network/set", Call::SetNetwork(settings), network),
    ]
}

/// Every variant once but [`Call::Unknown`], with its method and the rights it had when the mapping was made explicit
/// (E321).
fn calls() -> Vec<(&'static str, Call, Reach)> {
    [
        first_calls(),
        session_calls(),
        tab_calls(),
        workspace_calls(),
        local_calls(),
    ]
    .concat()
}

#[test]
fn every_call_is_a_request_of_its_method_and_reads_as_it_was_sent() {
    for (method, call, reach) in calls() {
        let message = Message::Call { id: 7, call };
        let json = sent(&message);
        assert_eq!(json["jsonrpc"], "2.0");
        assert_eq!(json["method"], method);
        assert!(json.get("params").is_none_or(Value::is_object), "{json}");
        let Message::Call { call, .. } = message else { return };
        assert_eq!(call.reach(), reach, "{method}");
        let subject = method.split_once('/').map(|(subject, _)| subject);
        let needed = subject.filter(|subject| !matches!(*subject, "connection" | "server"));
        assert_eq!(call.needs(), needed, "a capability is named as its subject");
        assert_eq!(came(&json), Incoming::Call { id: 7, call: Ok(call) });
    }
}

#[test]
fn params_that_are_not_needed_may_be_missing_and_new_ones_are_skipped() {
    let read = |json: Value| match came(&json) {
        Incoming::Call { call: Ok(call), .. } => call,
        other => panic!("{other:?}"),
    };
    let request =
        |method: &str, params: Value| read(json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}));
    assert_eq!(request("server/status", json!({"deeply": true})), Call::Status);
    assert_eq!(request("server/restart", json!({})), Call::Restart { if_idle: false });
    let listed = read(json!({"jsonrpc": "2.0", "id": 1, "method": "tab/list"}));
    assert_eq!(listed, Call::Tabs { workspace: None });
    assert_eq!(
        request("terminal/close", json!({"terminal": 3, "gently": true})),
        Call::CloseTerminal { id: 3 }
    );
}

#[test]
fn an_unknown_method_is_named_and_one_whose_params_do_not_fit_is_refused_by_its_id() {
    for unknown in ["tab/paint", "dance", "session/"] {
        let read = came(&json!({"jsonrpc": "2.0", "id": 9, "method": unknown, "params": {"x": 1}}));
        let call = Ok(Call::Unknown(unknown.into()));
        assert_eq!(read, Incoming::Call { id: 9, call });
    }
    let broken = came(&json!({"jsonrpc": "2.0", "id": 9, "method": "session/end", "params": {"session": "one"}}));
    let Incoming::Call { id: 9, call: Err(why) } = broken else {
        panic!("{broken:?}");
    };
    assert!(why.is(refusal::MALFORMED) && why.reason.contains("one"), "{why}");
}

#[test]
fn a_subject_of_nobody_known_belongs_to_an_add_on() {
    let request = json!({"jsonrpc": "2.0", "id": 1, "method": "org.example.holograms/show", "params": {"at": [1.50]}});
    let Incoming::Call { call: Ok(call), .. } = came(&request) else {
        panic!("a call");
    };
    assert_eq!(call.needs(), Some("org.example.holograms"));
    let Call::Addon { call: shown, .. } = &call else {
        panic!("{call:?}");
    };
    assert_eq!(shown.text(), r#"{"method":"show","params":{"at":[1.5]}}"#);
    assert_eq!(sent(&Message::Call { id: 1, call }), request);
    let event = json!({"jsonrpc": "2.0", "method": "window/report_again"});
    let expected = Event::Addon {
        addon: WINDOW.into(),
        event: content(&json!({"method": "report_again"})),
    };
    assert_eq!(came(&event), Incoming::Event(expected.clone()));
    assert_eq!(sent(&Message::Event(expected)), event);
}

#[test]
fn a_frame_without_a_message_is_refused_for_what_it_is() {
    for (body, code) in [
        ("{\"jsonrpc\":\"2.0\"", refusal::NO_JSON),
        ("no json", refusal::NO_JSON),
        ("[]", refusal::INVALID),
        (
            r#" [{"jsonrpc":"2.0","id":1,"method":"connection/ping"}]"#,
            refusal::INVALID,
        ),
        (r#"{"jsonrpc":"2.0","id":1}"#, refusal::INVALID),
        (
            r#"{"jsonrpc":"1.0","id":1,"method":"connection/ping"}"#,
            refusal::INVALID,
        ),
        (r#"{"id":1,"method":"connection/ping"}"#, refusal::INVALID),
        (
            r#"{"jsonrpc":"2.0","id":"a","method":"connection/ping"}"#,
            refusal::INVALID,
        ),
        (r#"{"jsonrpc":"2.0","result":{}}"#, refusal::INVALID),
    ] {
        let read = Incoming::read(body.as_bytes());
        assert!(
            matches!(&read, Incoming::Invalid(why) if why.is(code)),
            "{body}: {read:?}"
        );
    }
    let refused = Message::Refused(Refusal::coded(refusal::INVALID, "x"));
    assert_eq!(
        sent(&refused),
        json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32600, "message": "x", "data": {"code": "invalid"}}})
    );
    assert!(matches!(came(&sent(&refused)), Incoming::Refused(_)));
}

fn tab() -> crate::TabEntry {
    crate::TabEntry {
        id: "t1".into(),
        kind: crate::TabKind::Agent,
        title: "Claude".into(),
        agent: Some("claude".into()),
        conversation: Some("conv".into()),
        session: Some(SERVER_SESSIONS + 1),
        terminal: None,
        trusted: false,
        once: Some("k".into()),
    }
}

/// A call with an answer and the fields of its result.
fn answers() -> Vec<(Call, Reply, &'static [&'static str])> {
    let terminal = crate::TerminalInfo {
        id: 3,
        cwd: "/".into(),
        title: "zsh".into(),
        front: TerminalFront::Agent("claude".into()),
        password: false,
        running: true,
        name: None,
        pid: 4,
    };
    let terminals = crate::TerminalList {
        revision: 2,
        terminals: vec![terminal],
    };
    let opened = crate::OpenedTerminal { id: 3, pid: 4 };
    let session = SessionEntry {
        id: 5,
        resume: Some("r".into()),
        title: Some("Fix".into()),
        parked: true,
    };
    let sessions = crate::SessionList {
        revision: 7,
        sessions: vec![session],
    };
    let list = crate::TabList {
        workspace: "w".into(),
        revision: 2,
        tabs: vec![tab()],
        epoch: "e1".into(),
    };
    let welcome = Welcome::new("i", "1", PROTOCOL, Capabilities::core());
    let workspaces = crate::WorkspaceList {
        revision: 3,
        workspaces: Vec::new(),
    };
    let orders = Call::addon(ORDERS, &json!({"method": "running"})).unwrap();
    vec![
        (Call::Ping, Reply::Pong { instance: "i".into() }, &["instance"]),
        (
            Call::After(earlier("session/start")),
            Reply::Started { session: 4 },
            &["session"],
        ),
        (
            Call::After(earlier("terminal/open")),
            Reply::Terminal(opened),
            &["pid", "terminal"],
        ),
        (Call::After(earlier("orders/new")), Reply::Answer(None), &[]),
        (Call::Shutdown, Reply::Done, &[]),
        (Call::Terminals, Reply::Terminals(terminals), &["revision", "terminals"]),
        (
            Call::Attach {
                id: 3,
                columns: 80,
                rows: 24,
                frames: None,
            },
            Reply::Attached { protocol: PROTOCOL },
            &["protocol"],
        ),
        (open(), Reply::Terminal(opened), &["pid", "terminal"]),
        (
            Call::SessionList,
            Reply::SessionList(sessions),
            &["revision", "sessions"],
        ),
        (Call::Tabs { workspace: None }, Reply::Tabs(vec![list]), &["workspaces"]),
        (
            Call::Workspaces,
            Reply::Workspaces(workspaces),
            &["revision", "workspaces"],
        ),
        (
            Call::Devices,
            Reply::Devices(crate::DeviceList::default()),
            &["devices", "revision"],
        ),
        (orders, Reply::Answer(None), &[]),
        (
            Call::Hello(Hello::new(ClientKind::Mac, "1")),
            Reply::Welcome(welcome),
            &["instance", "protocol", "version"],
        ),
    ]
}

#[test]
fn a_call_under_a_clients_id_is_asked_after_by_its_method_and_one_without_is_not() {
    let payload = || content(&json!({}));
    let once = || "o".to_owned();
    let new = json!({"method": "new", "params": {"folder": "/w", "once": "o"}});
    for (call, asked) in [
        (open(), earlier("terminal/open")),
        (
            Call::StartSession {
                launch: payload(),
                once: once(),
            },
            earlier("session/start"),
        ),
        (
            Call::Session {
                id: 5,
                command: content(&json!({"send": {}})),
                once: Some(once()),
            },
            earlier("session/send"),
        ),
        (
            Call::SessionHandle {
                id: 5,
                call: content(&json!({"act": "compact"})),
                once: Some(once()),
            },
            earlier("session/compact"),
        ),
        (Call::addon(ORDERS, &new).unwrap(), earlier("orders/new")),
        (tab_call("tab/open"), earlier("tab/open")),
        (tab_call("tab/start"), earlier("tab/start")),
    ] {
        assert_eq!(call.earlier(), Some(asked), "{call:?}");
    }
    for call in [
        Call::Session {
            id: 5,
            command: payload(),
            once: None,
        },
        Call::addon(ORDERS, &json!({"method": "running"})).unwrap(),
        tab_call("tab/register"),
        Call::Terminals,
    ] {
        assert_eq!(call.earlier(), None, "{call:?}");
    }
}

#[test]
fn every_result_is_an_object_and_reads_as_what_its_call_expects() {
    for (call, reply, fields) in answers() {
        let json = sent(&Message::Reply {
            id: 2,
            reply: reply.clone(),
        });
        let result = json["result"].as_object().unwrap_or_else(|| panic!("{json}"));
        for field in fields {
            assert!(result.contains_key(*field), "{json}");
        }
        let Incoming::Reply { id: 2, reply: answered } = came(&json) else {
            panic!("{json}");
        };
        assert_eq!(answered.read(call.expects()).unwrap(), reply);
    }
    let other = json!({"jsonrpc": "2.0", "id": 4, "result": null});
    let Incoming::Reply { id: 4, reply } = came(&other) else {
        panic!("a result that is null is still one");
    };
    assert!(reply.clone().read(Call::Status.expects()).is_err());
    assert_eq!(reply.read(Call::Shutdown.expects()).unwrap(), Reply::Done);
}

#[test]
fn a_refusal_answers_any_call_as_an_error() {
    let reply = Reply::Refused(Refusal::outdated(9));
    let json = sent(&Message::Reply {
        id: 3,
        reply: reply.clone(),
    });
    assert_eq!(json["error"]["data"], json!({"code": "outdated", "revision": 9}));
    assert!(json.get("result").is_none());
    let Incoming::Reply { reply: answered, .. } = came(&json) else {
        panic!("{json}");
    };
    assert_eq!(answered.read(Call::Status.expects()).unwrap(), reply);
}

#[test]
fn every_event_is_a_notification_of_its_method() {
    let clients = vec![ClientInfo {
        kind: ClientKind::Bridge,
        version: "1".into(),
    }];
    let front = Event::TerminalFront {
        id: 7,
        front: TerminalFront::Agent("claude".into()),
        password: false,
        pid: 42,
    };
    for (method, event) in [
        ("server/clients", Event::Clients { clients }),
        ("server/ending", Event::Ending),
        ("terminal/changed", Event::TerminalsChanged { revision: 2 }),
        ("session/changed", Event::SessionsChanged { revision: 3 }),
        ("device/changed", Event::DevicesChanged { revision: 4 }),
        ("terminal/ended", Event::TerminalEnded { id: 7, code: None }),
        ("terminal/front", front),
        ("feed/fed", Event::SessionFed { id: 7 }),
        (
            "tab/changed",
            Event::TabsChanged {
                workspace: "w".into(),
                revision: 3,
            },
        ),
        ("workspace/changed", Event::WorkspacesChanged { revision: 4 }),
    ] {
        let json = sent(&Message::Event(event.clone()));
        assert_eq!((&json["method"], json.get("id")), (&json!(method), None));
        let subject = method.split_once('/').map(|(subject, _)| subject);
        assert_eq!(
            event.needs(),
            subject.filter(|subject| *subject != "server"),
            "{method}"
        );
        assert_eq!(came(&json), Incoming::Event(event));
    }
    let newer = json!({"jsonrpc": "2.0", "method": "terminal/front", "params": {
        "terminal": 7, "front": {"hologram": "x"}, "password": false, "pid": 1}});
    assert!(matches!(
        came(&newer),
        Incoming::Event(Event::TerminalFront {
            front: TerminalFront::Unknown,
            ..
        })
    ));
    let unknown = json!({"jsonrpc": "2.0", "method": "tab/painted", "params": {}});
    assert_eq!(came(&unknown), Incoming::Event(Event::Unknown("tab/painted".into())));
}

#[test]
fn the_handshake_takes_the_newest_protocol_both_speak() {
    let speaks = |oldest, newest| Hello {
        protocols: Protocols { oldest, newest },
        ..Hello::new(ClientKind::Mac, "x")
    };
    assert_eq!(negotiate(&Hello::new(ClientKind::Cli, "x")), Ok(PROTOCOL));
    assert_eq!(negotiate(&speaks(OLDEST_PROTOCOL, PROTOCOL + 5)), Ok(PROTOCOL));
    for (oldest, newest) in [(PROTOCOL + 1, PROTOCOL + 2), (1, OLDEST_PROTOCOL - 1), (PROTOCOL, 1)] {
        let why = negotiate(&speaks(oldest, newest)).unwrap_err();
        assert!(why.is(refusal::NO_COMMON_PROTOCOL));
        let words = format!("client speaks protocols {oldest}–{newest}, server {OLDEST_PROTOCOL}–{PROTOCOL}");
        assert_eq!(why.reason, words);
    }
}

#[test]
fn a_handshake_keeps_what_it_does_not_know_and_a_debug_build_says_such_itself() {
    let hello: Hello = serde_json::from_value(json!({
        "kind": "toaster", "version": "1", "protocols": {"oldest": 6, "newest": 9}, "mood": "good",
        "limits": {"message_bytes": 1000, "warmth": 3},
    }))
    .unwrap();
    assert!(matches!(hello.kind, ClientKind::Unknown(_)));
    assert_eq!(hello.capabilities, Capabilities::default());
    assert_eq!(hello.more["mood"], "good");
    assert_eq!(
        (hello.limits.message_bytes, hello.limits.silence_ms),
        (Some(1000), None)
    );
    assert_eq!(hello.limits.more["warmth"], 3);

    let hello = Hello::new(ClientKind::Mac, "x");
    let welcome = Welcome::new("i", "1", PROTOCOL, Capabilities::core());
    for (capabilities, more) in [
        (&hello.capabilities, &hello.more),
        (&welcome.capabilities, &welcome.more),
    ] {
        let greased = capabilities.names().filter(|name| name.starts_with("grease."));
        assert_eq!(greased.count(), 1);
        assert_eq!(more.len(), 1);
        let is_exact = |value: &serde_json::Value| value.as_u64().is_some_and(|number| number < 1 << 53);
        assert!(more.values().all(is_exact));
    }
    assert!(hello.now_ms.is_some_and(|now| now > 1_700_000_000_000));
}

#[test]
fn a_server_that_cannot_tell_what_runs_is_idle_to_no_client() {
    let status = |running: &[&str], unknown| Status {
        running: running.iter().map(|name| (*name).to_owned()).collect(),
        unknown,
        ..Status::default()
    };
    assert!(status(&[], false).is_idle());
    assert!(!status(&[], true).is_idle());
    assert!(!status(&["claude"], false).is_idle());
}
