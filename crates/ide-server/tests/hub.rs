//! The server over a real socket: handshake, status, events and the ways it ends.
#![expect(clippy::unwrap_used, reason = "test support: a failure is the test's report")]

use std::sync::mpsc;
use std::time::Duration;

use ide_server::{Client, Ending, Hub};
use ide_wire::{Call, ClientKind, Endpoint, Event, Reply};

const WAIT: Duration = Duration::from_secs(5);

fn server() -> (ide_core::testing::Scratch, Endpoint, mpsc::Receiver<Ending>) {
    let dir = ide_core::testing::Scratch::new("server-hub");
    let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let (tx, rx) = mpsc::channel();
    let hub = Hub::new("9.9.9", move |ending| {
        let _ = tx.send(ending);
    });
    ide_server::serve(endpoint.listen().unwrap(), hub).unwrap();
    (dir, endpoint, rx)
}

#[test]
fn a_client_is_welcomed_and_listed() {
    let (_dir, endpoint, _ended) = server();
    let client = Client::connect(&endpoint, ClientKind::Mac, "1.0.0").unwrap();
    assert_eq!(client.welcome().version, "9.9.9");
    assert_eq!(client.welcome().protocol, ide_wire::PROTOCOL);
    let Reply::Status(status) = client.call(Call::Status, WAIT).unwrap() else {
        panic!("no status");
    };
    assert_eq!(status.pid, std::process::id());
    assert_eq!(status.clients.len(), 1);
    assert_eq!(status.clients[0].kind, ClientKind::Mac);
}

#[test]
fn others_hear_when_a_client_comes_and_goes() {
    let (_dir, endpoint, _ended) = server();
    let watcher = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let (tx, rx) = mpsc::channel();
    watcher.on_event(move |event| {
        if let Some(Event::Clients { clients }) = event {
            let _ = tx.send(clients.len());
        }
    });
    assert_eq!(
        rx.recv_timeout(WAIT).unwrap(),
        1,
        "it hears its own arrival, which came before its listener"
    );
    let other = Client::connect(&endpoint, ClientKind::Cli, "1").unwrap();
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), 2);
    drop(other);
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), 1);
}

#[test]
fn shutdown_and_restart_end_the_server_after_telling_the_clients() {
    let (_dir, endpoint, ended) = server();
    let client = Client::connect(&endpoint, ClientKind::Cli, "1").unwrap();
    let (tx, rx) = mpsc::channel();
    client.on_event(move |event| {
        if let Some(Event::Ending) = event {
            let _ = tx.send(());
        }
    });
    assert_eq!(
        client.call(Call::Restart { if_idle: false }, WAIT).unwrap(),
        Reply::Done
    );
    assert_eq!(ended.recv_timeout(WAIT).unwrap(), Ending::Restart);
    rx.recv_timeout(WAIT).unwrap();
    assert_eq!(client.call(Call::Shutdown, WAIT).unwrap(), Reply::Done);
    assert_eq!(ended.recv_timeout(WAIT).unwrap(), Ending::Quit);
}

#[test]
fn nothing_is_answered_before_the_handshake() {
    use std::io::{BufReader, Write};
    let (_dir, endpoint, _ended) = server();
    let mut stream = endpoint.connect().unwrap();
    let call = ide_wire::Message::Call {
        id: 1,
        call: Call::Status,
    };
    stream.write_all(&call.to_frame().unwrap()).unwrap();
    let mut reader = BufReader::new(stream);
    let body = ide_process::framing::read(&mut reader).unwrap().unwrap();
    let ide_wire::Incoming::Reply { id: 1, reply } = ide_wire::Incoming::read(&body) else {
        panic!("the call is answered");
    };
    assert!(matches!(reply.0, Err(why) if why.is(ide_wire::refusal::OUT_OF_TURN)));
}

#[test]
fn without_a_server_connecting_fails() {
    let dir = ide_core::testing::Scratch::new("server-none");
    let missing = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    assert!(Client::connect(&missing, ClientKind::Cli, "1").is_err());
}
