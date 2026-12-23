use ide_wire_types::{Incoming, Message, TerminalFront, TerminalList, refusal};
use serde_json::{Value, json};

use super::route::{Route, Way};
use super::without_icloud::{for_icloud, is_refusal, lost_one, server_of, were_direct_only};
use super::*;

#[test]
fn an_address_without_a_port_gets_the_default_one() {
    let port = ide_wire_net::DEFAULT_PORT;
    assert_eq!(with_port("box.tailnet.ts.net"), format!("box.tailnet.ts.net:{port}"));
    assert_eq!(with_port("100.64.1.2:9000"), "100.64.1.2:9000");
    assert_eq!(with_port("fd7a:115c:a1e0::1"), format!("[fd7a:115c:a1e0::1]:{port}"));
    assert_eq!(with_port("[fd7a:115c:a1e0::1]:9000"), "[fd7a:115c:a1e0::1]:9000");
}

pub(super) fn server(name: &str, mark: u8) -> Server {
    Server {
        name: name.into(),
        addresses: vec![format!("100.64.0.{mark}:7341")],
        credentials: Credentials::shared("d".into(), ide_wire_net::Key([0; 32]), Fingerprint([mark; 32])),
        prefix: None,
    }
}

#[test]
fn terminals_become_sessions_of_one_workspace_per_folder() {
    let status = Status {
        instance: "7-1".into(),
        version: "1".into(),
        ..Status::default()
    };
    let terminal = |id, cwd: &str| TerminalInfo {
        id,
        cwd: cwd.into(),
        title: String::new(),
        front: TerminalFront::Agent("claude".into()),
        password: false,
        running: true,
        name: None,
        pid: 1,
    };
    let snapshot = snapshot(
        "box",
        &status,
        &[terminal(1, "/w/a"), terminal(2, "/w/a"), terminal(3, "/w/b")],
    );
    assert_eq!(snapshot.workspaces.len(), 2);
    assert_eq!(snapshot.sessions.len(), 3);
    assert_eq!(snapshot.sessions[0].title, "a");
    assert_eq!(snapshot.sessions[0].detail, "claude");
    assert!(
        snapshot
            .sessions
            .iter()
            .all(|session| session.id.starts_with("direct:"))
    );
}

#[test]
fn a_direct_snapshot_is_listed_under_the_record_icloud_keeps_it_under() {
    let mut snapshot = Snapshot::default();
    snapshot.workspaces.push(Workspace {
        id: "abc.def.0-w1".into(),
        name: "app".into(),
        path: "~/app".into(),
        mac: "Studio".into(),
        remote: None,
        agents: Vec::new(),
        trusted: true,
        runs_untrusted: false,
        orders: false,
        git: None,
        ci: None,
        served: None,
    });
    let (prefix, publication) = publication(&server("box", 1), snapshot.clone(), 5.0);
    assert_eq!(prefix.as_deref(), Some("abc.def.0"));
    assert_eq!(publication.record, "mac-abc.def.0");
    let icloud = Publication {
        record: "mac-abc.def.0".into(),
        modified: 4.0,
        snapshot,
    };
    let mut shown = vec![icloud];
    Publication::take_in(&mut shown, &publication.record.clone(), Some(publication));
    assert_eq!(shown.len(), 1, "one entry for a server read both ways");
    assert!((shown[0].modified - 5.0).abs() < f64::EPSILON);
}

#[test]
fn a_server_that_answered_counts_as_connected() {
    let (known, silent, liar) = (server("box", 101), server("box", 102), server("box", 103));
    let snapshot = Snapshot {
        prefix: "connected.1".into(),
        ..Snapshot::default()
    };
    answered(&[], &known, "100.64.0.101:7341", &snapshot).unwrap();
    assert!(connected(&known));
    assert!(!connected(&silent), "the same name is another server");
    assert!(answered(&[], &liar, "100.64.0.103:7341", &snapshot).is_err());
    assert_eq!(
        Route::of_prefix("connected.1").way(),
        Way::Direct(Box::new(known)),
        "its ids lead to it still"
    );
    assert!(!connected(&liar));
}

#[test]
fn a_server_without_workspaces_is_listed_under_its_prefix_and_routed() {
    let empty = Snapshot {
        prefix: "srv.1.0".into(),
        ..Snapshot::default()
    };
    let (prefix, publication) = publication(&server("box", 1), empty, 5.0);
    assert_eq!(prefix.as_deref(), Some("srv.1.0"));
    assert_eq!(publication.record, "mac-srv.1.0");
    let (prefix, older) = publication_of_older();
    assert_eq!(prefix, None);
    assert_eq!(older.record, format!("direct-{}", "01".repeat(32)));
}

/// The error of a call the server answers with `error`.
fn refused(error: &Value) -> io::Error {
    let answer = json!({ "jsonrpc": "2.0", "id": 1, "error": error });
    match Incoming::read(answer.to_string().as_bytes()) {
        Incoming::Reply { reply, .. } => reply.0.unwrap_err().into(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_refusal_is_told_by_its_code() {
    let cases = [
        (json!({ "code": -32000, "message": "not a command" }), false, None),
        (
            json!({ "code": -32000, "message": "nicht bekannt", "data": { "code": "unknown_command" } }),
            true,
            Some("nicht bekannt"),
        ),
        (
            json!({ "code": -32000, "message": "ruht", "data": { "code": "resting" } }),
            false,
            Some("ruht"),
        ),
        (
            json!({ "code": -32000, "message": "voll", "data": { "code": "busy", "passing": true } }),
            false,
            None,
        ),
    ];
    for (came, old, for_good) in cases {
        let error = refused(&came);
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!((too_old(&error), refused_for_good(&error)), (old, for_good), "{came}");
    }
}

/// A connection over `stream` to a server that offers `can`.
fn connection(stream: UnixStream, can: Capabilities) -> Connection {
    Connection {
        exchange: Exchange::over(stream, MAX_FRAME),
        address: "box:7".into(),
        can,
    }
}

/// What `call` came to on a connection to a server that offers `can` and answers its one call with `result`, with that
/// call; a call that never went out has none.
fn asked<T>(can: Capabilities, result: Value, call: impl FnOnce(&mut Connection) -> T) -> (T, Option<Call>) {
    let (ours, mut theirs) = UnixStream::pair().unwrap();
    let server = std::thread::spawn(move || {
        let body = ide_wire_net::read_frame(&mut theirs).unwrap()?;
        let Incoming::Call { id, call: Ok(call) } = Incoming::read(&body) else {
            panic!("the iPhone sends calls only");
        };
        let news = json!({ "jsonrpc": "2.0", "method": "holograms/shown", "params": {} });
        let question = json!({ "jsonrpc": "2.0", "id": id, "method": "holograms/ask", "params": {} });
        let reply = json!({ "jsonrpc": "2.0", "id": id, "result": result });
        for message in [news, question, reply] {
            ide_wire_net::write_frame(&mut theirs, message.to_string().as_bytes()).unwrap();
        }
        Some(call)
    });
    let mut connection = connection(ours, can);
    let came = call(&mut connection);
    drop(connection);
    (came, server.join().unwrap())
}

#[test]
fn a_command_goes_to_the_addon_for_the_iphone() {
    let command = Command {
        id: "c-1".into(),
        sent: 1.0,
        action: Action::Stop { session: "m-a1".into() },
    };
    let done = Answered {
        outcome: ide_companion::Outcome::Done,
        detail: None,
        asset: None,
        unclear: false,
    };
    let result = json!({ "answer": done });
    let can = Capabilities::core().with(&[PHONE]);
    let (came, call) = asked(can, result, |connection| connection.companion_command(&command));
    assert_eq!(came.unwrap().outcome, ide_companion::Outcome::Done);
    let Some(Call::Addon { addon, call }) = call else {
        panic!("not the add-on's call: {call:?}");
    };
    assert_eq!(addon, PHONE);
    assert_eq!(call.read_method::<PhoneCall>(), Ok(PhoneCall::Command(command)));
}

#[test]
fn a_call_larger_than_the_server_takes_stays_here() {
    let command = Command {
        id: "c".repeat(200),
        sent: 1.0,
        action: Action::Stop { session: "m-a1".into() },
    };
    let can = Capabilities::core().with(&[PHONE]);
    let (came, call) = asked(can, json!({}), |connection| {
        connection.exchange.limits.message_bytes = Some(200);
        connection.companion_command(&command)
    });
    let error = came.unwrap_err();
    assert!(refused_for_good(&error).is_some(), "{error}");
    assert_eq!(call, None);
}

#[test]
fn a_server_that_offers_no_phone_shows_its_terminals_and_is_not_asked_for_more() {
    let status = serde_json::to_value(Status {
        instance: "i".into(),
        ..Status::default()
    })
    .unwrap();
    let without = Capabilities::core().without(TERMINALS);
    let (read, call) = asked(without, status, |connection| read_one(&server("box", 1), connection));
    assert_eq!(call, Some(Call::Status), "neither the phone's calls nor its terminals");
    let read = read.unwrap();
    assert_eq!((read.mac.as_str(), read.sessions.len()), ("box", 0));
}

/// The read timeout `command` runs under on a connection whose server reads the call, reports the timeout its
/// socket has then and refuses it; with the timeout the connection has afterwards. The server's end stays open,
/// as macOS refuses a socket option on a socket whose peer closed.
fn timeouts_of(action: Action) -> (Option<Duration>, Option<Duration>) {
    let (ours, theirs) = UnixStream::pair().unwrap();
    ours.set_read_timeout(Some(ASK)).unwrap();
    let watched = ours.try_clone().unwrap();
    let server = std::thread::spawn(move || {
        let mut theirs = theirs;
        let body = ide_wire_net::read_frame(&mut theirs).unwrap().unwrap();
        let during = watched.read_timeout().unwrap();
        let id = serde_json::from_slice::<Value>(&body).unwrap()["id"].clone();
        let refused = json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32000, "message": "no" } });
        ide_wire_net::write_frame(&mut theirs, &serde_json::to_vec(&refused).unwrap()).unwrap();
        (during, theirs)
    });
    let mut connection = connection(ours, Capabilities::core().with(&[PHONE]));
    let command = Command {
        id: "c-1".into(),
        sent: 0.0,
        action,
    };
    let answered = connection.companion_command(&command);
    let (during, _open) = server.join().unwrap();
    assert_eq!(answered.unwrap_err().to_string(), "no", "the server refused it");
    (during, connection.exchange.stream().read_timeout().unwrap())
}

#[test]
fn a_command_waits_as_long_as_its_kind_needs_and_the_connection_then_reads_quickly_again() {
    let session = || "s-1".to_string();
    let start = Action::NewTerminal {
        workspace: "w".into(),
        command: None,
    };
    let fetch = Action::Fetch(ide_companion::Want::Terminal { session: session() });
    let act = Action::Stop { session: session() };
    for (action, wanted) in [(start, START), (fetch, ASK), (act, ACT)] {
        let (during, after) = timeouts_of(action);
        let during = during.unwrap();
        assert!(
            during <= wanted && during + Duration::from_secs(2) > wanted,
            "{during:?}"
        );
        assert_eq!(after, Some(ASK));
    }
    assert!(
        START > Duration::from_secs(30),
        "longer than the server waits for an agent to start"
    );
}

fn publication_of_older() -> (Option<String>, Publication) {
    publication(&server("box", 1), Snapshot::default(), 5.0)
}

#[test]
fn the_app_introduces_itself_as_a_phone_that_reads_whole_answers_alone() {
    let body = Message::Call {
        id: 1,
        call: Call::Hello(hello("1.2")),
    }
    .to_body()
    .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "connection/hello",
            "params": {
                "kind": "phone",
                "version": "1.2",
                "protocols": { "oldest": OLDEST_PROTOCOL, "newest": PROTOCOL },
                "capabilities": ["heartbeat"],
                "limits": { "message_bytes": MAX_FRAME },
            },
        })
    );
}

#[test]
fn what_a_newer_server_adds_changes_nothing_in_what_the_app_shows() {
    let list = json!({
        "revision": 3,
        "holograms": [],
        "terminals": [{
            "terminal": 4, "folder": "/w", "title": "", "front": { "hologram": "blender" }, "password": false,
            "running": true, "pid": 7, "depth": 3,
        }],
    });
    let (terminals, call) = asked(Capabilities::core(), list, Connection::terminals);
    assert_eq!(call, Some(Call::Terminals));
    let terminals = terminals.unwrap();
    let status = Status::default();
    assert_eq!(snapshot("box", &status, &terminals).sessions[0].detail, "blender");
    let empty = serde_json::to_value(TerminalList::default()).unwrap();
    let (terminals, _) = asked(Capabilities::core(), empty, Connection::terminals);
    assert_eq!(terminals.unwrap(), []);
}

#[test]
fn a_server_icloud_does_not_lead_to_is_known_again_after_a_restart() {
    let linux = Server {
        prefix: Some("lone.1".into()),
        ..server("evo", 121)
    };
    let studio = server("studio", 122);
    let session = "lone.1-s1".to_owned();
    assert!(!Route::to(&session).is_direct_only());
    were_direct_only(&[], std::slice::from_ref(&linux));
    let gone = ("lone.2".to_owned(), server("gone", 123).fingerprint());
    let kept = [gone, ("lone.1".to_owned(), linux.fingerprint())];
    were_direct_only(&kept, &[linux.clone(), studio]);
    assert!(!Route::to(&session).icloud_leads_there());
    assert!(
        for_icloud(vec![session]).is_empty(),
        "iCloud must not name its sessions"
    );
    assert!(!lost_one(), "no read tried it in this run");
}

#[test]
fn a_workspace_on_another_machine_names_its_server() {
    let mut workspace = Workspace {
        id: "lone.9-w1".into(),
        name: "app".into(),
        path: "~/app".into(),
        mac: "Studio".into(),
        remote: Some("evo".into()),
        agents: Vec::new(),
        trusted: true,
        runs_untrusted: false,
        orders: false,
        git: None,
        ci: None,
        served: None,
    };
    assert_eq!(server_of(&workspace).as_deref(), Some("evo"));
    workspace.remote = None;
    assert_eq!(server_of(&workspace), None, "the Mac's own");
}

#[test]
fn a_refusal_of_the_apps_version_is_none_of_the_call() {
    let refused = |code: &str| io::Error::from(Refusal::coded(code, "no"));
    assert!(is_refusal(&refused("gone")));
    assert!(!is_refusal(&refused(refusal::NO_COMMON_PROTOCOL)));
    assert!(!is_refusal(&io::Error::from(io::ErrorKind::TimedOut)));
}
