use std::io::{BufReader, Write};
use std::os::unix::net::UnixStream;

use ide_process::framing;
use ide_rpc::pieces::{Joined, Joiner, Limits};
use ide_wire::{ClientKind, DeviceKind, Hello};

use crate::origin::Peer;

use super::*;

fn hub() -> Arc<Hub> {
    Hub::new("9.9.9", |_| {})
}

fn device(kind: DeviceKind) -> Origin {
    Origin::Device(Peer {
        id: "d".into(),
        name: "n".into(),
        kind,
    })
}

#[test]
fn a_client_that_names_signs_of_life_is_let_go_once_silent_whatever_it_is() {
    let hub = hub();
    let silence = |origin: &Origin, can: Capabilities, alive| {
        let connection = Connection::new(&hub, origin.clone());
        connection.can.set(can).unwrap();
        connection.alive.store(alive, Ordering::Relaxed);
        connection.silence()
    };
    let quiet = || Capabilities::core().without(capability::HEARTBEAT);
    for origin in [device(DeviceKind::Mac), device(DeviceKind::Phone)] {
        for alive in [false, true] {
            assert_eq!(silence(&origin, Capabilities::core(), alive), Some(SILENCE));
            assert_eq!(
                silence(&origin, quiet(), alive),
                None,
                "its signs of life may come late"
            );
        }
    }
    let local = |can, alive| silence(&Origin::Local, can, alive);
    assert_eq!(
        local(Capabilities::core(), false),
        None,
        "a command behind an ssh bridge may send none"
    );
    assert_eq!(local(Capabilities::core(), true), Some(SILENCE), "an app behind one");
    assert_eq!(local(quiet(), true), None);
    assert!(SILENCE >= Duration::from_secs(4 * 20), "one sign may be late");
}

/// Sends `calls` over a connection from `origin` and gives the limit the server then puts on its silence.
fn limit(origin: Origin, calls: Vec<Call>) -> Option<Duration> {
    let hub = hub();
    let (server, mut client) = UnixStream::pair().unwrap();
    let watched = server.try_clone().unwrap();
    let last = i64::try_from(calls.len()).unwrap();
    let frames: Vec<u8> = (1..)
        .zip(calls)
        .flat_map(|(id, call)| Message::Call { id, call }.to_frame().unwrap())
        .collect();
    client.write_all(&frames).unwrap();
    crate::serve::accept(&hub, server, origin, crate::serve::seat()).unwrap();
    let mut reader = BufReader::new(client);
    loop {
        let body = framing::read(&mut reader).unwrap().unwrap();
        if matches!(Incoming::read(&body), Incoming::Reply { id, .. } if id == last) {
            return watched.read_timeout().unwrap();
        }
    }
}

#[test]
fn the_limit_holds_for_the_hello_a_real_app_sends() {
    let hello = || Call::Hello(Hello::new(ClientKind::Bridge, "1"));
    assert_eq!(limit(device(DeviceKind::Mac), vec![hello()]), Some(SILENCE));
    assert_eq!(limit(Origin::Local, vec![hello()]), None);
    assert_eq!(limit(Origin::Local, vec![hello(), Call::Ping]), Some(SILENCE));
}

/// A connection of a client that can do all and reads nothing until the returned socket is read.
fn unread() -> (Arc<Connection>, Arc<Transport<Asked>>, UnixStream) {
    let (server, client) = UnixStream::pair().unwrap();
    let connection = Connection::new(&hub(), Origin::Local);
    connection.can.set(Capabilities::core()).unwrap();
    let receiver: Arc<dyn Receiver<Asked>> = connection.clone();
    let input = server.try_clone().unwrap();
    let transport = Transport::start(input, server, receiver, "server", "test").unwrap();
    let _ = connection.transport.set(Arc::clone(&transport));
    (connection, transport, client)
}

#[test]
fn a_thread_that_does_not_fit_the_queue_is_put_off_and_the_connection_stays() {
    let (connection, transport, client) = unread();
    let large = Content::of(&"x".repeat(8 << 20)).unwrap();
    const ANSWERS: i64 = 16;
    for id in 0..ANSWERS {
        connection.answering(Place::control(), id, true, None)(Reply::Answer(Some(large.clone())));
    }
    assert!(transport.is_open());
    let mut reader = BufReader::new(client);
    let (mut whole, mut busy) = (0, 0);
    while whole + busy < ANSWERS {
        let body = framing::read(&mut reader).unwrap().unwrap();
        match Incoming::read(&body) {
            Incoming::Reply {
                reply: Answered(Ok(_)), ..
            } => whole += 1,
            Incoming::Reply {
                reply: Answered(Err(why)),
                ..
            } if why.passing => busy += 1,
            other => panic!("not an answer: {other:?}"),
        }
    }
    assert!(whole > 0 && busy > 0, "{whole} whole, {busy} put off");
}

#[test]
fn an_answer_of_a_change_that_does_not_fit_the_queue_ends_the_connection() {
    let (connection, transport, _client_that_reads_nothing) = unread();
    let large = Content::of(&"x".repeat(8 << 20)).unwrap();
    for id in 0..32 {
        connection.answering(Place::control(), id, false, None)(Reply::Answer(Some(large.clone())));
        if !transport.is_open() {
            assert!(id > 0, "one answer always fits");
            return;
        }
    }
    panic!("the client waits for an answer that was dropped (E473)");
}

#[test]
fn a_call_sent_right_behind_the_hello_is_answered_after_the_welcome() {
    let hub = hub();
    let (server, mut client) = UnixStream::pair().unwrap();
    let calls = [Call::Hello(Hello::new(ClientKind::Mac, "1")), Call::Ping, Call::Status];
    let expected = calls.each_ref().map(Call::expects);
    let frames: Vec<u8> = (1..)
        .zip(calls)
        .flat_map(|(id, call)| Message::Call { id, call }.to_frame().unwrap())
        .collect();
    client.write_all(&frames).unwrap();
    crate::serve::accept(&hub, server, Origin::Local, crate::serve::seat()).unwrap();
    let mut reader = BufReader::new(client);
    let mut replies = Vec::new();
    while replies.len() < 3 {
        let body = framing::read(&mut reader).unwrap().unwrap();
        if let Incoming::Reply { id, reply } = Incoming::read(&body) {
            replies.push((id, reply.read(expected[replies.len()]).unwrap()));
        }
    }
    assert!(matches!(
        &replies[..],
        [(1, Reply::Welcome(_)), (2, Reply::Pong { .. }), (3, Reply::Status(_))]
    ));
}

/// What `hub` answers a client that says in its hello that it is `theirs` to a change it sends under the id `once`.
fn changed(hub: &Arc<Hub>, theirs: Option<u64>, once: &str) -> Answered {
    let (server, mut client) = UnixStream::pair().unwrap();
    let hello = Hello {
        now_ms: theirs,
        ..Hello::new(ClientKind::Mac, "1")
    };
    let change = Call::Session {
        id: 7,
        command: Content::of(&ide_session::Command::StopTurn).unwrap(),
        once: Some(once.to_owned()),
    };
    let frames: Vec<u8> = (1..)
        .zip([Call::Hello(hello), change])
        .flat_map(|(id, call)| Message::Call { id, call }.to_frame().unwrap())
        .collect();
    client.write_all(&frames).unwrap();
    crate::serve::accept(hub, server, device(DeviceKind::Mac), crate::serve::seat()).unwrap();
    let mut reader = BufReader::new(client);
    loop {
        let body = framing::read(&mut reader).unwrap().unwrap();
        if let Incoming::Reply { id: 2, reply } = Incoming::read(&body) {
            return reply;
        }
    }
}

#[test]
fn after_the_calls_were_lost_a_client_is_judged_by_its_own_clock_and_one_without_to_the_safe_side() {
    const MINUTE: u64 = 60_000;
    let scratch = ide_core::testing::Scratch::new("server-connection-clocks");
    let file = scratch.path().join("calls.json");
    std::fs::write(&file, b"{damaged").unwrap();
    let hub = hub();
    let now = Hello::new(ClientKind::Mac, "1").now_ms.unwrap();
    // The damage was found five minutes ago.
    (hub.agents()).keep_once_in(file, ide_core::clock::now_ms_f64() - 5.0 * 60_000.0);
    let made = |at: u64, n: u32| format!("prompt-t{:x}-1-{n}", u128::from(at) * 1_000_000);
    let ahead = 90 * MINUTE;
    let told = Some(now + ahead);
    let unclear = |reply: &Answered| matches!(reply, Answered(Err(why)) if why.is(refusal::UNCLEAR));
    assert!(
        unclear(&changed(&hub, told, &made(now + ahead - 7 * MINUTE, 1))),
        "made before the damage, though its clock names a later time"
    );
    assert!(!unclear(&changed(&hub, told, &made(now + ahead - MINUTE, 2))));
    let reply = changed(&hub, None, &made(now - MINUTE, 3));
    assert!(unclear(&reply), "how far its clock is off is unknown: {reply:?}");
}

/// Reads the next reply of `reader`, joining what comes in pieces, and the number of pieces read before it.
fn next_reply(joiner: &mut Joiner, reader: &mut BufReader<UnixStream>) -> (i64, Answered, usize) {
    let mut parts = 0;
    loop {
        match joiner.read(reader).unwrap() {
            Joined::Part => parts += 1,
            Joined::End => panic!("the server hung up"),
            Joined::Message(body) => {
                if let Incoming::Reply { id, reply } = Incoming::read(&body) {
                    return (id, reply, parts);
                }
            }
        }
    }
}

/// A connection of a client that introduces itself with `hello`, whose welcome was read.
fn greeted(origin: Origin, hello: Hello) -> (Arc<Connection>, BufReader<UnixStream>, UnixStream) {
    let hub = hub();
    let (server, mut client) = UnixStream::pair().unwrap();
    let call = Call::Hello(hello);
    client
        .write_all(&Message::Call { id: 1, call }.to_frame().unwrap())
        .unwrap();
    let input = server.try_clone().unwrap();
    let connection = crate::serve::converse(&hub, input, server, (origin, crate::serve::seat())).unwrap();
    let mut reader = BufReader::new(client.try_clone().unwrap());
    let body = framing::read(&mut reader).unwrap().unwrap();
    assert!(matches!(
        Incoming::read(&body),
        Incoming::Reply {
            id: 1,
            reply: Answered(Ok(_))
        }
    ));
    // The hub must outlive the test's calls, which the connection alone does not see to.
    #[expect(clippy::disallowed_methods, reason = "the hub outlives the test's calls")]
    std::mem::forget(hub);
    (connection, reader, client)
}

#[test]
fn a_sign_of_life_passes_a_large_answer_for_a_client_that_joins_pieces() {
    let (connection, mut reader, mut client) = greeted(Origin::Local, Hello::new(ClientKind::Mac, "1"));
    let large = Content::of(&"x".repeat(4 << 20)).unwrap();
    connection.answering(Place::control(), 2, false, None)(Reply::Answer(Some(large.clone())));
    let mut joiner = Joiner::new(Limits::STANDARD);
    while joiner.read(&mut reader).unwrap() != Joined::Part {}
    let ping = Message::Call {
        id: 3,
        call: Call::Ping,
    };
    client.write_all(&ping.to_frame().unwrap()).unwrap();
    let (id, reply, _) = next_reply(&mut joiner, &mut reader);
    assert_eq!(id, 3, "before the large answer is through");
    assert!(reply.0.is_ok());
    let (id, reply, parts) = next_reply(&mut joiner, &mut reader);
    assert!(parts > 0);
    assert_eq!(id, 2);
    let session = Call::SessionHandle {
        id: 1,
        call: large.clone(),
        once: None,
    };
    assert_eq!(reply.read(session.expects()).unwrap(), Reply::Answer(Some(large)));
}

#[test]
fn a_client_that_names_no_pieces_gets_every_answer_whole() {
    let mut hello = Hello::new(ClientKind::Mac, "1");
    hello.capabilities = hello.capabilities.without(capability::PIECES);
    let (connection, mut reader, _client) = greeted(Origin::Local, hello);
    let large = Content::of(&"x".repeat(1 << 20)).unwrap();
    connection.answering(Place::control(), 2, false, None)(Reply::Answer(Some(large)));
    loop {
        let head = framing::read_head(&mut reader).unwrap().unwrap();
        assert_eq!(head.part, None);
        let mut body = Vec::new();
        framing::read_body(&mut reader, head.length, &mut body).unwrap();
        if matches!(Incoming::read(&body), Incoming::Reply { id: 2, .. }) {
            break;
        }
    }
}

#[test]
fn a_client_gets_no_message_above_its_limit_and_hears_the_servers_own() {
    let hello = |message_bytes| {
        let mut hello = Hello::new(ClientKind::Mac, "1");
        hello.limits.message_bytes = message_bytes;
        hello
    };
    let large = || Reply::Answer(Content::of(&"x".repeat(10_000)).ok());
    for (takes, whole) in [(Some(5_000), false), (Some(u64::MAX), true), (None, true)] {
        let (connection, mut reader, _client) = greeted(Origin::Local, hello(takes));
        connection.answering(Place::control(), 2, false, None)(large());
        let (_, reply, _) = next_reply(&mut Joiner::new(Limits::STANDARD), &mut reader);
        assert_eq!(reply.0.is_ok(), whole, "{takes:?}");
        assert!(whole || matches!(reply.0, Err(why) if why.is(refusal::TOO_LARGE)));
    }
    let (connection, _reader, _client) = greeted(device(DeviceKind::Mac), hello(None));
    let told = connection.limits();
    assert_eq!(told.silence_ms, Some(90_000));
    assert!(told.message_bytes.is_some() && told.piece_bytes.is_some() && told.once_ms.is_some());
}

/// What the server sends a client whose first frame holds `body`, until it ends the connection.
fn first_frame(body: &[u8]) -> Vec<Vec<u8>> {
    let hub = hub();
    let (server, mut client) = UnixStream::pair().unwrap();
    client.write_all(&framing::frame(body)).unwrap();
    crate::serve::accept(&hub, server, Origin::Local, crate::serve::seat()).unwrap();
    let mut reader = BufReader::new(client);
    let mut frames = Vec::new();
    while let Some(body) = framing::read(&mut reader).unwrap() {
        frames.push(body);
    }
    frames
}

#[test]
fn a_first_frame_without_a_hello_this_server_can_take_is_refused_by_its_code_and_ends_the_connection() {
    let named = |protocols: &str| {
        format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"connection/hello","params":{{"kind":"mac","version":"9","protocols":{protocols}}}}}"#
        )
    };
    for (body, code) in [
        (named(r#"{"oldest":7,"newest":9}"#), refusal::NO_COMMON_PROTOCOL),
        (named("7"), refusal::BAD_HELLO),
    ] {
        let frames = first_frame(body.as_bytes());
        let [frame] = &frames[..] else {
            panic!("one answer: {frames:?}");
        };
        assert!(
            matches!(Incoming::read(frame), Incoming::Reply { id: 1, reply: Answered(Err(why)) } if why.is(code)),
            "{code}"
        );
    }
    let frames = first_frame(b"no json");
    assert!(
        matches!(&frames[..], [frame] if matches!(Incoming::read(frame), Incoming::Refused(why) if why.is(refusal::NO_JSON)))
    );
}

#[test]
fn a_paired_device_manages_no_devices_even_in_pieces() {
    let (_connection, mut reader, mut client) = greeted(device(DeviceKind::Mac), Hello::new(ClientKind::Mac, "1"));
    let calls = [
        Call::PairingCode,
        Call::Devices,
        Call::RevokeDevice { id: "d".into() },
        Call::Network,
    ];
    let mut joiner = Joiner::new(Limits::STANDARD);
    for (id, call) in (2..).zip(calls) {
        let body = Message::Call { id, call }.to_body().unwrap();
        let (first, second) = body.split_at(body.len() / 2);
        for part in [first, second] {
            let piece = framing::part(&format!("{id} {}", body.len()), part);
            client.write_all(&piece).unwrap();
        }
        let (answered, reply, _) = next_reply(&mut joiner, &mut reader);
        assert_eq!(answered, id);
        assert!(matches!(&reply.0, Err(why) if why.is(refusal::LOCAL_ONLY)), "{reply:?}");
    }
}

/// Whether a client hears of the server's end before the answer to a sign of life it sends after it.
fn hears_events((connection, mut reader, mut client): (Arc<Connection>, BufReader<UnixStream>, UnixStream)) -> bool {
    connection.send_event(Event::Ending);
    let ping = Message::Call {
        id: 2,
        call: Call::Ping,
    };
    client.write_all(&ping.to_frame().unwrap()).unwrap();
    let (mut heard, mut answered) = (false, false);
    // The answer may overtake the event, which then follows it.
    while !answered || (connection.can(capability::EVENTS) && !heard) {
        match Incoming::read(&framing::read(&mut reader).unwrap().unwrap()) {
            Incoming::Event(Event::Ending) => heard = true,
            Incoming::Reply { id: 2, .. } => answered = true,
            _ => {}
        }
    }
    heard
}

#[test]
fn what_a_client_names_decides_about_windows_and_events_and_not_its_kind() {
    let strange = ClientKind::Unknown(ide_core::unknown::Unknown::named("desktop"));
    let named = |kind: &ClientKind, names: &[&str]| Hello {
        capabilities: Capabilities::core().with(names),
        ..Hello::new(kind.clone(), "1")
    };
    for kind in [strange, ClientKind::Mac, ClientKind::Phone] {
        let both = greeted(Origin::Local, named(&kind, &[WINDOW, capability::EVENTS]));
        assert!(both.0.has_windows(), "{kind:?}");
        assert!(hears_events(both), "{kind:?}");
        let neither = greeted(Origin::Local, named(&kind, &[]));
        assert!(!neither.0.has_windows(), "{kind:?}");
        assert!(!hears_events(neither), "{kind:?}");
    }
    let hello = || named(&ClientKind::Mac, &[WINDOW]);
    let (phone, _reader, _client) = greeted(device(DeviceKind::Phone), hello());
    assert!(
        !phone.has_windows(),
        "a paired device's windows are the user's only on a Mac (E468)"
    );
    let (mac, _reader, _client) = greeted(device(DeviceKind::Mac), hello());
    assert!(mac.has_windows());
}

#[test]
fn this_builds_clients_name_whether_they_read_events() {
    let names = |kind| Hello::new(kind, "1").capabilities;
    for kind in [ClientKind::Mac, ClientKind::Cli, ClientKind::Bridge] {
        assert!(names(kind).can(capability::EVENTS));
    }
    assert!(!names(ClientKind::Phone).can(capability::EVENTS));
}

#[test]
fn a_question_above_the_clients_limit_is_not_asked_and_such_news_end_the_connection() {
    let mut hello = Hello::new(ClientKind::Mac, "1");
    hello.capabilities = Capabilities::core().with(&[WINDOW, capability::EVENTS]);
    hello.limits.message_bytes = Some(5_000);
    let (connection, mut reader, _client) = greeted(Origin::Local, hello);
    let large = || Content::of(&serde_json::json!({"method": "show", "params": {"text": "x".repeat(10_000)}})).unwrap();
    let (tell, heard) = std::sync::mpsc::channel();
    let answered = Box::new(move |answer| drop(tell.send(answer)));
    connection.ask(WINDOW, large(), Duration::from_secs(600), answered);
    let wait = Duration::from_secs(10);
    let dropped = Err(std::sync::mpsc::RecvTimeoutError::Disconnected);
    assert_eq!(heard.recv_timeout(wait), dropped, "no answer, at once");
    assert!(connection.transport.get().unwrap().is_open());

    connection.send_event(Event::Addon {
        addon: WINDOW.to_owned(),
        event: large(),
    });
    reader.get_ref().set_read_timeout(Some(wait)).unwrap();
    while let Some(body) = framing::read(&mut reader).unwrap() {
        assert!(body.len() <= 5_000, "nothing above the limit came");
    }
}

#[test]
fn a_message_without_an_once_reaches_no_session() {
    let (_connection, mut reader, mut client) = greeted(Origin::Local, Hello::new(ClientKind::Mac, "1"));
    for session in [7, ide_wire::FACTORY_SESSIONS + 1] {
        for method in ["session/send", "session/steer"] {
            let params = serde_json::json!({"session": session, "message": {"text": "x"}});
            let call = serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": method, "params": params});
            client.write_all(&framing::frame(call.to_string().as_bytes())).unwrap();
            let (_, reply, _) = next_reply(&mut Joiner::new(Limits::STANDARD), &mut reader);
            assert!(matches!(reply.0, Err(why) if why.is(refusal::MALFORMED)), "{method}");
        }
    }
}

/// The next answer from `reader` with its call's id, past the events before it.
fn next_answer(reader: &mut BufReader<UnixStream>) -> (i64, Answered) {
    loop {
        let body = framing::read(reader).unwrap().unwrap();
        if let Incoming::Reply { id, reply } = Incoming::read(&body) {
            return (id, reply);
        }
    }
}

#[test]
fn a_terminal_that_waits_for_the_login_shell_holds_up_no_other_call_of_its_client() {
    let hub = hub();
    let held = hub.terminals().hold_environment();
    let dir = ide_core::testing::Scratch::new("connection-terminal-aside");
    let open = Call::OpenTerminal {
        spec: ide_wire::TerminalSpec {
            program: ide_wire::TerminalProgram::Command {
                program: "/bin/cat".into(),
                args: Vec::new(),
            },
            cwd: dir.path().to_path_buf(),
            columns: 80,
            rows: 24,
            env: Vec::new(),
            shell_integration: false,
            ssh_integration: false,
            scrollback: 100,
            name: None,
        },
        once: "t-1".into(),
    };
    let (server, mut client) = UnixStream::pair().unwrap();
    client.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let calls = [
        Call::Hello(Hello::new(ClientKind::Mac, "1")),
        open.clone(),
        Call::Ping,
        open.clone(),
    ];
    for (id, call) in (1..).zip(calls) {
        client
            .write_all(&Message::Call { id, call }.to_frame().unwrap())
            .unwrap();
    }
    crate::serve::accept(&hub, server, Origin::Local, crate::serve::seat()).unwrap();
    let mut reader = BufReader::new(client);
    assert_eq!(next_answer(&mut reader).0, 1);
    let (id, pong) = next_answer(&mut reader);
    assert_eq!(id, 3, "the sign of life is answered while the shell is asked");
    assert!(pong.0.is_ok());
    let (id, repeat) = next_answer(&mut reader);
    assert_eq!(id, 4);
    assert!(
        repeat.0.is_err_and(|why| why.is(refusal::RUNNING)),
        "a repeat finds the first under way and starts no second terminal"
    );
    drop(held);
    let (id, opened) = next_answer(&mut reader);
    assert_eq!(id, 2);
    let Ok(Reply::Terminal(opened)) = opened.read(open.expects()) else {
        panic!("no terminal");
    };
    assert_eq!(hub.terminals().list().len(), 1);
    hub.terminals().close(opened.id);
}

#[test]
fn a_client_with_too_many_slow_calls_is_put_off_until_one_of_them_ends() {
    let (connection, mut reader, mut client) = greeted(Origin::Local, Hello::new(ClientKind::Mac, "1"));
    let mut running: Vec<_> = (0..ASIDE).map(|_| connection.aside.take().unwrap()).collect();
    let mut close = |id: i64| {
        let call = Call::CloseTab { tab: "none".into() };
        client
            .write_all(&Message::Call { id, call }.to_frame().unwrap())
            .unwrap();
        let (answered, reply) = next_answer(&mut reader);
        assert_eq!(answered, id);
        reply.0
    };
    assert!(close(2).is_err_and(|why| why.is(refusal::BUSY) && why.passing));
    running.pop();
    for id in 3..6 {
        assert!(close(id).is_ok(), "each call gives its place back before its answer");
    }
}
