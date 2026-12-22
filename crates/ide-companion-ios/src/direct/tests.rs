use super::without_icloud::{
    direct_only, for_icloud, icloud_leads_to, is_refusal, lost_one, server_of, were_direct_only,
};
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
        now_ms: 1,
    };
    let terminal = |id, cwd: &str| Terminal {
        id,
        cwd: cwd.into(),
        title: String::new(),
        front: Some("claude".into()),
        running: true,
        name: None,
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
    assert_eq!(route("connected.1"), Some(known), "its ids lead to it still");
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
        let error = Refused::from(serde_json::from_value::<Problem>(came.clone()).unwrap()).error();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!((too_old(&error), refused_for_good(&error)), (old, for_good), "{came}");
    }
}

/// A connection over `stream` to a server that offers `can`.
fn connection(stream: UnixStream, can: Capabilities) -> Connection {
    Connection {
        stream,
        next: 0,
        address: "box:7".into(),
        can,
        limits: Limits::default(),
    }
}

/// What `call` came to on a connection to a server that offers `can` and answers its one call with `result`, with that
/// call; a call that never went out has none.
fn asked<T>(can: Capabilities, result: Value, call: impl FnOnce(&mut Connection) -> T) -> (T, Option<ide_wire::Call>) {
    let (ours, mut theirs) = UnixStream::pair().unwrap();
    let server = std::thread::spawn(move || {
        let body = ide_wire_net::read_frame(&mut theirs).unwrap()?;
        let ide_wire::Incoming::Call { id, call: Ok(call) } = ide_wire::Incoming::read(&body) else {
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
    let Some(ide_wire::Call::Addon { addon, call }) = call else {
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
        connection.limits.message_bytes = Some(200);
        connection.companion_command(&command)
    });
    let error = came.unwrap_err();
    assert!(refused_for_good(&error).is_some(), "{error}");
    assert_eq!(call, None);
}

#[test]
fn a_server_that_offers_no_phone_shows_its_terminals_and_is_not_asked_for_more() {
    let status = json!({ "instance": "i", "version": "1", "now_ms": 1 });
    let without = Capabilities::core().without(TERMINALS);
    let (read, call) = asked(without, status, |connection| read_one(&server("box", 1), connection));
    assert_eq!(
        call,
        Some(ide_wire::Call::Status),
        "neither the phone's calls nor its terminals"
    );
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
        let body = ide_wire_net::read_frame_up_to(&mut theirs, MAX_FRAME).unwrap().unwrap();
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
    (during, connection.stream.read_timeout().unwrap())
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

/// What `ide-wire` reads the request `method` of the app as.
fn read(method: &str, params: &Value) -> ide_wire::Call {
    let body = request(1, method, params).to_string();
    match ide_wire::Incoming::read(body.as_bytes()) {
        ide_wire::Incoming::Call { id: 1, call: Ok(call) } => call,
        other => panic!("{method}: {other:?}"),
    }
}

/// The result `ide-wire` answers with `reply`, read as the app reads it.
fn result_of<T: DeserializeOwned>(reply: ide_wire::Reply) -> T {
    let body = ide_wire::Message::Reply { id: 1, reply }.to_body().unwrap();
    let came: Came = serde_json::from_slice(&body).unwrap();
    assert!(came.id == 1 && came.method.is_none());
    serde_json::from_str(came.result.expect("a result").get()).unwrap()
}

/// The app speaks `ide-wire` without its crate, which does not build for iOS; this holds the two together.
#[test]
fn the_hand_made_requests_and_answers_are_those_of_ide_wire() {
    assert_eq!(PROTOCOL, ide_wire::PROTOCOL);
    assert_eq!(OLDEST_PROTOCOL, ide_wire::OLDEST_PROTOCOL);
    let session = "p-a1".to_owned();
    for call in [PhoneCall::Snapshot, PhoneCall::Thread { session }, PhoneCall::Bridge] {
        let (method, params) = addon_call(&call).unwrap();
        let ide_wire::Call::Addon { addon, call: read } = read(&method, &params) else {
            panic!("{method} is not the add-on's");
        };
        assert_eq!((addon.as_str(), read.read_method::<PhoneCall>()), (PHONE, Ok(call)));
    }
    assert_eq!(read("connection/ping", &json!({})), ide_wire::Call::Ping);
    assert_eq!(read("server/status", &json!({})), ide_wire::Call::Status);
    assert_eq!(read("terminal/list", &json!({})), ide_wire::Call::Terminals);
    let ide_wire::Call::Hello(hello) = read("connection/hello", &hello("1")) else {
        panic!("the greeting is ide-wire's");
    };
    assert_eq!(hello.kind, ide_wire::ClientKind::Phone);
    assert_eq!(hello.capabilities, ide_wire::Capabilities::default().with(&[HEARTBEAT]));
    assert_eq!(hello.limits.message_bytes, u64::try_from(MAX_FRAME).ok());

    let offered = ide_wire::Capabilities::core().with(&[PHONE]);
    let mut welcome = ide_wire::Welcome::new("i", "1", PROTOCOL, offered);
    welcome.limits.silence_ms = Some(60_000);
    let welcome: Welcome = result_of(ide_wire::Reply::Welcome(welcome));
    assert!(welcome.capabilities.can(PHONE) && welcome.capabilities.can(TERMINALS));
    assert_eq!(welcome.limits.silence_ms, Some(60_000));
    let status: Status = result_of(ide_wire::Reply::Status(ide_wire::Status {
        instance: "i".into(),
        now_ms: 5,
        ..ide_wire::Status::default()
    }));
    assert_eq!((status.instance.as_str(), status.now_ms), ("i", 5));
    let list: TerminalList = result_of(ide_wire::Reply::Terminals(ide_wire::TerminalList {
        revision: 3,
        terminals: vec![ide_wire::TerminalInfo {
            id: 4,
            cwd: "/w".into(),
            title: "t".into(),
            front: ide_wire::TerminalFront::Unknown,
            password: false,
            running: true,
            name: None,
            pid: 0,
        }],
    }));
    assert_eq!(list.terminals[0].id, 4);
}

#[test]
fn a_server_icloud_does_not_lead_to_is_known_again_after_a_restart() {
    let linux = Server {
        prefix: Some("lone.1".into()),
        ..server("evo", 121)
    };
    let studio = server("studio", 122);
    let session = "lone.1-s1".to_owned();
    assert_eq!(direct_only("lone.1"), None);
    were_direct_only(&[], std::slice::from_ref(&linux));
    let gone = ("lone.2".to_owned(), server("gone", 123).fingerprint());
    let kept = [gone, ("lone.1".to_owned(), linux.fingerprint())];
    were_direct_only(&kept, &[linux.clone(), studio]);
    assert!(!icloud_leads_to("lone.1"));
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
    let refused = |code: &str| {
        let problem = json!({ "code": -32000, "message": "no", "data": { "code": code } });
        Refused::from(serde_json::from_value::<Problem>(problem).unwrap()).error()
    };
    assert!(is_refusal(&refused("gone")));
    assert!(!is_refusal(&refused(fit::NO_COMMON_PROTOCOL)));
    assert!(!is_refusal(&io::Error::from(io::ErrorKind::TimedOut)));
}
