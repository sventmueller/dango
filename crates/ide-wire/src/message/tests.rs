use super::*;

#[test]
fn every_message_survives_the_round_trip() {
    let messages = [
        Message::Call {
            id: 7,
            call: Call::Hello(Hello::new(ClientKind::Mac, "1.2.3")),
        },
        Message::Call {
            id: 8,
            call: Call::Status,
        },
        Message::Reply {
            id: 8,
            reply: Reply::Status(Status {
                instance: "a".into(),
                version: "1".into(),
                pid: 4,
                started: 5,
                clients: vec![ClientInfo {
                    kind: ClientKind::Bridge,
                    version: "1".into(),
                }],
                build: "7-8".into(),
                icloud: None,
                factory_off: None,
                running: Some(vec!["claude".into()]),
                now_ms: Some(1_766_000_000_000),
            }),
        },
        Message::Reply {
            id: 9,
            reply: Reply::Refused { reason: "no".into() },
        },
        Message::Event {
            seq: 1,
            event: Event::Ending,
        },
        Message::Event {
            seq: 2,
            event: Event::Ask {
                id: 3,
                ask: Ask::Diagnostics {
                    root: "/w".into(),
                    path: Some("/w/src/main.rs".into()),
                },
            },
        },
        Message::Call {
            id: 10,
            call: Call::Answer {
                id: 3,
                answer: Some("[]".into()),
            },
        },
    ];
    for message in messages {
        assert_eq!(Message::from_body(&message.to_body()).unwrap(), message);
    }
}

#[test]
fn a_status_from_an_older_server_does_not_say_what_runs() {
    let old = r#"{"instance":"i","version":"1.0.34","pid":1,"started":0,"clients":[]}"#;
    let status: Status = serde_json::from_str(old).unwrap();
    assert_eq!(status.running, None);
}

#[test]
fn the_handshake_takes_the_newest_protocol_both_speak() {
    assert_eq!(negotiate(&Hello::new(ClientKind::Cli, "x")), Ok(PROTOCOL));
    let newer = Hello {
        protocols: (OLDEST_PROTOCOL, PROTOCOL + 5),
        ..Hello::new(ClientKind::Mac, "x")
    };
    assert_eq!(negotiate(&newer), Ok(PROTOCOL));
}

#[test]
fn the_handshake_refuses_a_client_too_new_or_too_old() {
    let too_new = Hello {
        protocols: (PROTOCOL + 1, PROTOCOL + 2),
        ..Hello::new(ClientKind::Mac, "x")
    };
    assert_eq!(
        negotiate(&too_new).map_err(|error| error.to_string()),
        Err(format!(
            "client speaks protocols {}–{}, server {OLDEST_PROTOCOL}–{PROTOCOL}",
            PROTOCOL + 1,
            PROTOCOL + 2
        ))
    );
    let backwards = Hello {
        protocols: (2, 1),
        ..Hello::new(ClientKind::Mac, "x")
    };
    assert!(negotiate(&backwards).is_err());
}

/// The variants of [`Call`], which [`variant`] numbers.
const VARIANTS: usize = 48;

/// The variant's place in [`network_rights`]; without a wildcard, a new variant fails to compile here too.
fn variant(call: &Call) -> usize {
    match call {
        Call::Hello(_) => 0,
        Call::Status => 1,
        Call::Shutdown => 2,
        Call::Restart => 3,
        Call::OpenTerminal(_) => 4,
        Call::Attach { .. } => 5,
        Call::Resize { .. } => 6,
        Call::Terminals => 7,
        Call::CloseTerminal { .. } => 8,
        Call::StartSession(_) => 9,
        Call::Session { .. } => 10,
        Call::SessionHandle { .. } => 11,
        Call::EndSession { .. } => 12,
        Call::Sessions => 13,
        Call::Answer { .. } => 14,
        Call::PairingCode => 15,
        Call::Devices => 16,
        Call::RevokeDevice { .. } => 17,
        Call::Network => 18,
        Call::SetNetwork(_) => 19,
        Call::PairDevice { .. } => 20,
        Call::NotOverNetwork { .. } => 21,
        Call::ReportWorkspaces(_) => 22,
        Call::Workspaces => 23,
        Call::CreateWorkspace(_) => 24,
        Call::RemoveWorkspace { .. } => 25,
        Call::RenameWorkspace { .. } => 26,
        Call::MoveWorkspace { .. } => 27,
        Call::TrustWorkspace { .. } => 28,
        Call::BrowseFolders { .. } => 29,
        Call::CompanionSnapshot => 30,
        Call::CompanionThread { .. } => 31,
        Call::CompanionCommand(_) => 32,
        Call::CompanionBridge => 33,
        Call::Factory(_) => 34,
        Call::StartSessionOnce { .. } => 35,
        Call::SessionOnce { .. } => 36,
        Call::SessionHandleOnce { .. } => 37,
        Call::SessionList => 38,
        Call::Ping => 39,
        Call::Tabs { .. } => 40,
        Call::OpenTab(_) => 41,
        Call::StartTab { .. } => 42,
        Call::CloseTab { .. } => 43,
        Call::RenameTab { .. } => 44,
        Call::MoveTab { .. } => 45,
        Call::RegisterTab(_) => 46,
        Call::RestartIfIdle => 47,
    }
}

/// Every variant once, with the rights it had when the mapping was made explicit (E321).
fn network_rights() -> Vec<(Call, Reach)> {
    let spec = TerminalSpec {
        program: TerminalProgram::LoginShell("/bin/zsh".into()),
        cwd: "/".into(),
        columns: 80,
        rows: 24,
        env: Vec::new(),
        shell_integration: false,
        ssh_integration: false,
        scrollback: 0,
        name: None,
    };
    let settings = crate::NetworkSettings {
        listen: crate::Listen::Automatic,
        port: 7341,
    };
    let any = Reach::Anywhere;
    vec![
        (Call::Hello(Hello::new(ClientKind::Phone, "1")), any),
        (Call::Status, any),
        (Call::Shutdown, any),
        (Call::Restart, any),
        (Call::OpenTerminal(spec), any),
        (
            Call::Attach {
                id: 1,
                columns: 80,
                rows: 24,
            },
            any,
        ),
        (
            Call::Resize {
                id: 1,
                columns: 80,
                rows: 24,
            },
            any,
        ),
        (Call::Terminals, any),
        (Call::CloseTerminal { id: 1 }, any),
        (Call::StartSession("{}".into()), any),
        (
            Call::Session {
                id: 1,
                command: "{}".into(),
            },
            any,
        ),
        (
            Call::SessionHandle {
                id: 1,
                call: "{}".into(),
            },
            any,
        ),
        (Call::EndSession { id: 1 }, any),
        (Call::Sessions, any),
        (Call::Answer { id: 1, answer: None }, any),
        (Call::PairingCode, Reach::Local("pairing")),
        (Call::Devices, Reach::Local("the list of devices")),
        (Call::RevokeDevice { id: "d".into() }, Reach::Local("revoking a device")),
        (Call::Network, Reach::Local("the network settings")),
        (Call::SetNetwork(settings), Reach::Local("the network settings")),
        (Call::PairDevice { name: "x".into() }, Reach::Local("pairing")),
        (Call::NotOverNetwork { call: "pairing".into() }, any),
        (Call::ReportWorkspaces("{}".into()), any),
        (Call::Workspaces, any),
    ]
    .into_iter()
    .chain(workspace_rights())
    .chain([
        (Call::CompanionSnapshot, any),
        (Call::CompanionThread { session: "1".into() }, any),
        (Call::CompanionCommand("{}".into()), any),
        (Call::CompanionBridge, any),
        (Call::Factory("{}".into()), any),
    ])
    .chain(session_rights())
    .collect()
}

/// The calls about sessions under a client's id, which go anywhere.
fn session_rights() -> Vec<(Call, Reach)> {
    let any = Reach::Anywhere;
    vec![
        (
            Call::StartSessionOnce {
                key: "k".into(),
                launch: "{}".into(),
            },
            any,
        ),
        (
            Call::SessionOnce {
                id: 1,
                command: "{}".into(),
                once: "c".into(),
            },
            any,
        ),
        (
            Call::SessionHandleOnce {
                id: 1,
                call: "{}".into(),
                once: "c".into(),
            },
            any,
        ),
        (Call::SessionList, any),
        (Call::Ping, any),
    ]
    .into_iter()
    .chain(tab_rights())
    .collect()
}

fn tab_rights() -> Vec<(Call, Reach)> {
    let any = Reach::Anywhere;
    vec![
        (Call::Tabs { workspace: None }, any),
        (
            Call::OpenTab(crate::NewTab {
                key: "k".into(),
                workspace: "w".into(),
                opening: crate::Opening::Terminal { spec: None },
                title: None,
                at: None,
            }),
            any,
        ),
        (
            Call::StartTab {
                key: "k".into(),
                tab: "t".into(),
                launch: None,
            },
            any,
        ),
        (Call::CloseTab { tab: "t".into() }, any),
        (
            Call::RenameTab {
                tab: "t".into(),
                title: "x".into(),
                revision: 1,
            },
            any,
        ),
        (
            Call::MoveTab {
                tab: "t".into(),
                to: 0,
                revision: 1,
            },
            any,
        ),
        (
            Call::RegisterTab(crate::KnownTab {
                workspace: "w".into(),
                kind: crate::TabKind::Terminal,
                title: "t".into(),
                agent: None,
                conversation: None,
                session: None,
                terminal: None,
                launch: None,
                key: None,
            }),
            any,
        ),
        (Call::RestartIfIdle, any),
    ]
}

/// The calls about the list of workspaces, which go anywhere.
fn workspace_rights() -> Vec<(Call, Reach)> {
    let any = Reach::Anywhere;
    vec![
        (
            Call::CreateWorkspace(crate::NewWorkspace {
                folder: "app".into(),
                name: None,
                make_folder: false,
                trust: false,
            }),
            any,
        ),
        (
            Call::RemoveWorkspace {
                id: "w".into(),
                stop: false,
            },
            any,
        ),
        (
            Call::RenameWorkspace {
                id: "w".into(),
                name: "n".into(),
                revision: 1,
            },
            any,
        ),
        (
            Call::MoveWorkspace {
                id: "w".into(),
                to: 0,
                revision: 1,
            },
            any,
        ),
        (
            Call::TrustWorkspace {
                id: "w".into(),
                trusted: true,
            },
            any,
        ),
        (Call::BrowseFolders { folder: None }, any),
    ]
}

#[test]
fn every_call_keeps_the_network_rights_it_had() {
    let rights = network_rights();
    let places: Vec<usize> = rights.iter().map(|(call, _)| variant(call)).collect();
    assert_eq!(places, (0..VARIANTS).collect::<Vec<_>>(), "each variant once, in order");
    for (call, reach) in rights {
        assert_eq!(call.reach(), reach, "{call:?}");
    }
}

#[test]
fn the_workspace_calls_and_answers_survive_the_round_trip() {
    let entry = crate::WorkspaceEntry {
        id: "0123".into(),
        folder: "/home/dev/app".into(),
        name: "app".into(),
        shown: "~/app".into(),
        trusted: true,
        trusted_on_phone: true,
    };
    let messages = [
        Message::Call {
            id: 1,
            call: Call::CreateWorkspace(crate::NewWorkspace {
                folder: "code/app".into(),
                name: Some("App".into()),
                make_folder: true,
                trust: true,
            }),
        },
        Message::Reply {
            id: 1,
            reply: Reply::Workspace(entry.clone()),
        },
        Message::Reply {
            id: 2,
            reply: Reply::Workspaces(crate::WorkspaceList {
                revision: 3,
                workspaces: vec![entry],
            }),
        },
        Message::Reply {
            id: 3,
            reply: Reply::Busy(vec!["claude".into()]),
        },
        Message::Reply {
            id: 4,
            reply: Reply::Stale(9),
        },
        Message::Event {
            seq: 1,
            event: Event::WorkspacesChanged { revision: 4 },
        },
    ];
    for message in messages {
        assert_eq!(Message::from_body(&message.to_body()).unwrap(), message);
    }
    let older: Call = serde_json::from_str(r#"{"call":"remove_workspace","with":{"id":"w"}}"#).unwrap();
    assert_eq!(
        older,
        Call::RemoveWorkspace {
            id: "w".into(),
            stop: false
        }
    );
}

#[test]
fn only_newer_clients_hear_that_the_workspaces_changed() {
    assert_eq!(
        Event::WorkspacesChanged { revision: 1 }.protocol(),
        crate::WORKSPACES_PROTOCOL
    );
    assert_eq!(Event::Ending.protocol(), OLDEST_PROTOCOL);
    const { assert!(crate::WORKSPACES_PROTOCOL <= PROTOCOL) };
}

#[test]
fn a_broken_body_is_an_error_not_a_panic() {
    assert!(Message::from_body(b"{\"type\":\"call\"").is_err());
    assert!(Message::from_body(b"{\"type\":\"nonsense\"}").is_err());
}

#[test]
fn the_calls_with_a_clients_id_and_their_replies_survive_the_round_trip() {
    let messages = [
        Message::Call {
            id: 1,
            call: Call::StartSessionOnce {
                key: "k".into(),
                launch: "{}".into(),
            },
        },
        Message::Call {
            id: 2,
            call: Call::SessionOnce {
                id: 5,
                command: "\"state\"".into(),
                once: "c-1".into(),
            },
        },
        Message::Call {
            id: 3,
            call: Call::SessionHandleOnce {
                id: 5,
                call: "\"is_ready\"".into(),
                once: "c-2".into(),
            },
        },
        Message::Call {
            id: 4,
            call: Call::SessionList,
        },
        Message::Call {
            id: 5,
            call: Call::Ping,
        },
        Message::Reply {
            id: 5,
            reply: Reply::Pong { instance: "i".into() },
        },
        Message::Reply {
            id: 4,
            reply: Reply::SessionList(vec![SessionEntry {
                id: 5,
                resume: Some("r".into()),
                parked: true,
            }]),
        },
        Message::Reply {
            id: 2,
            reply: Reply::Running,
        },
        Message::Reply {
            id: 2,
            reply: Reply::Unclear { reason: "x".into() },
        },
        Message::Reply {
            id: 6,
            reply: Reply::Malformed { reason: "y".into() },
        },
    ];
    for message in messages {
        assert_eq!(Message::from_body(&message.to_body()).unwrap(), message);
    }
    const { assert!(SESSIONS_PROTOCOL <= PROTOCOL) };
}

#[test]
fn a_call_or_reply_that_does_not_fit_is_told_by_its_id() {
    let call = br#"{"type":"call","id":9,"call":{"call":"from_the_future"}}"#;
    let (id, reason) = unreadable_call(call).expect("a call with an id");
    assert_eq!(id, 9);
    assert!(reason.contains("from_the_future"), "{reason}");
    assert_eq!(unreadable_reply(call), None, "it is no reply");
    let reply = br#"{"type":"reply","id":4,"reply":{"reply":"from_the_future"}}"#;
    assert_eq!(unreadable_reply(reply).map(|(id, _)| id), Some(4));
    let fine = Message::Call {
        id: 1,
        call: Call::Ping,
    }
    .to_body();
    assert_eq!(unreadable_call(&fine), None, "a call that fits is no case");
    assert_eq!(
        unreadable_call(b"not json"),
        None,
        "without an id there is no one to answer"
    );
}

fn tab_entry() -> crate::TabEntry {
    crate::TabEntry {
        id: "t1".into(),
        kind: crate::TabKind::Agent,
        title: "Claude".into(),
        agent: Some("claude".into()),
        conversation: Some("conv".into()),
        session: Some(SERVER_SESSIONS + 1),
        terminal: None,
        trusted: false,
        key: Some("k".into()),
    }
}

#[test]
fn the_tab_calls_their_replies_and_event_survive_the_round_trip() {
    let entry = tab_entry();
    assert!(entry.runs());
    let messages = [
        Message::Call {
            id: 1,
            call: Call::Tabs { workspace: None },
        },
        Message::Call {
            id: 2,
            call: Call::OpenTab(crate::NewTab {
                key: "k".into(),
                workspace: "w".into(),
                opening: crate::Opening::Terminal { spec: None },
                title: None,
                at: Some(0),
            }),
        },
        Message::Call {
            id: 3,
            call: Call::StartTab {
                key: "k2".into(),
                tab: "t1".into(),
                launch: None,
            },
        },
        Message::Call {
            id: 4,
            call: Call::MoveTab {
                tab: "t1".into(),
                to: 2,
                revision: 5,
            },
        },
        Message::Call {
            id: 5,
            call: Call::RegisterTab(crate::KnownTab {
                workspace: "w".into(),
                kind: crate::TabKind::Terminal,
                title: "zsh".into(),
                agent: None,
                conversation: None,
                session: None,
                terminal: Some(3),
                launch: None,
                key: Some("k".into()),
            }),
        },
        Message::Reply {
            id: 1,
            reply: Reply::Tabs(vec![crate::TabList {
                workspace: "w".into(),
                revision: 2,
                tabs: vec![entry.clone()],
                reported: true,
                epoch: "e1".into(),
            }]),
        },
        Message::Reply {
            id: 2,
            reply: Reply::Tab(entry),
        },
        Message::Event {
            seq: 1,
            event: Event::TabsChanged {
                workspace: "w".into(),
                revision: 3,
            },
        },
    ];
    for message in messages {
        assert_eq!(Message::from_body(&message.to_body()).unwrap(), message);
    }
    let older: Call = serde_json::from_str(
        r#"{"call":"open_tab","with":{"key":"k","workspace":"w","opening":{"agent":{"agent":"codex"}}}}"#,
    )
    .unwrap();
    assert!(matches!(
        older,
        Call::OpenTab(crate::NewTab {
            opening: crate::Opening::Agent { launch: None, .. },
            at: None,
            ..
        })
    ));
    assert_eq!(
        Event::TabsChanged {
            workspace: "w".into(),
            revision: 1
        }
        .protocol(),
        crate::TABS_PROTOCOL
    );
    const { assert!(crate::TABS_PROTOCOL == PROTOCOL) };
}
