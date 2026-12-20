use std::cell::Cell;
use std::os::unix::net::UnixStream;
use std::thread::JoinHandle;

use ide_wire_net::{Credentials, Key};
use serde_json::{Value, json};

use super::*;
use crate::direct::Limits;
use crate::direct::capability::Capabilities;

fn server(mark: u8) -> Server {
    Server {
        name: format!("box-{mark}"),
        addresses: Vec::new(),
        credentials: Credentials::shared("phone".into(), Key([0; 32]), Fingerprint([mark; 32])),
        prefix: None,
    }
}

fn connection(stream: UnixStream) -> Connection {
    Connection {
        stream,
        next: 0,
        address: "box:7".into(),
        can: Capabilities::default(),
        limits: Limits::default(),
    }
}

/// A connection whose server is gone, so a call on it fails.
fn hung_up_connection() -> Connection {
    let (ours, _theirs) = UnixStream::pair().unwrap();
    connection(ours)
}

/// A connection whose server answers one sign of life.
fn answering() -> (Connection, JoinHandle<()>) {
    let (ours, mut theirs) = UnixStream::pair().unwrap();
    let server = std::thread::spawn(move || {
        let body = ide_wire_net::read_frame(&mut theirs).unwrap().unwrap();
        let call: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(call["method"], "connection/ping");
        let reply = json!({ "jsonrpc": "2.0", "id": call["id"], "result": { "instance": "i" } });
        ide_wire_net::write_frame(&mut theirs, reply.to_string().as_bytes()).unwrap();
    });
    (connection(ours), server)
}

fn kept(server: &Server) -> bool {
    lock(&slot(server.credentials.fingerprint)).is_some()
}

fn failing(kind: io::ErrorKind) -> io::Result<u32> {
    Err(io::Error::from(kind))
}

#[test]
fn only_a_closed_connection_counts_as_hung_up() {
    assert!(hung_up(&io::Error::from(io::ErrorKind::UnexpectedEof)));
    assert!(hung_up(&io::Error::from(io::ErrorKind::BrokenPipe)));
    assert!(
        !hung_up(&io::Error::from(io::ErrorKind::WouldBlock)),
        "a timeout may have reached the server"
    );
    assert!(!hung_up(&io::Error::from(io::ErrorKind::InvalidData)));
}

/// One test, as the pool and whether the app is in front are the process's.
#[test]
fn connections_are_kept_while_in_front_and_reopened_only_after_a_hang_up() {
    let nowhere = with(&server(1), "1", |_| Ok(1));
    assert_eq!(
        nowhere.unwrap_err().kind(),
        io::ErrorKind::NotFound,
        "a server without addresses cannot be reached"
    );
    keeps_what_answers(&server(2));
    reopens_after_a_hang_up(&server(3));
    pings_drop_what_no_longer_answers(&server(4), &server(5));
    leaving_the_front_closes_and_keeps_nothing(&server(6));
}

fn keeps_what_answers(target: &Server) {
    let opened = Cell::new(0);
    let open = || {
        opened.set(opened.get() + 1);
        Ok(hung_up_connection())
    };
    assert_eq!(with_opened(target, open, |_| Ok(5)).unwrap(), 5);
    assert!(kept(target), "an answered call keeps its connection");
    assert_eq!(with_opened(target, open, |_| Ok(6)).unwrap(), 6);
    let refused = with_opened(target, open, |_| failing(io::ErrorKind::PermissionDenied));
    assert_eq!(refused.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    assert!(kept(target), "a refusal is an answer");
    assert_eq!(opened.get(), 1, "the kept connection serves the later calls");
    let late = with_opened(target, open, |_| failing(io::ErrorKind::WouldBlock));
    assert_eq!(late.unwrap_err().kind(), io::ErrorKind::WouldBlock);
    assert!(!kept(target), "a connection that took too long is dropped");
    assert_eq!(
        opened.get(),
        1,
        "nor opened again, as the call may have been carried out"
    );
    let refused = with_opened(target, open, |_| failing(io::ErrorKind::PermissionDenied));
    assert_eq!(refused.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    assert!(kept(target), "a new connection whose call was refused is kept");
}

fn reopens_after_a_hang_up(target: &Server) {
    let open = || Ok(hung_up_connection());
    with_opened(target, open, |_| Ok(0)).unwrap();
    let calls = Cell::new(0);
    let again = with_opened(target, open, |_| {
        calls.set(calls.get() + 1);
        if calls.get() == 1 {
            failing(io::ErrorKind::UnexpectedEof)
        } else {
            Ok(7)
        }
    });
    assert_eq!(again.unwrap(), 7, "a hang-up is followed by a new connection");
    assert!(kept(target));
    let nonsense = with_opened(&server(30), open, |_| failing(io::ErrorKind::InvalidData));
    assert_eq!(nonsense.unwrap_err().kind(), io::ErrorKind::InvalidData);
    assert!(
        !kept(&server(30)),
        "a new connection that answered nonsense is not kept"
    );
    let unreachable = with_opened(&server(31), || Err(io::Error::from(io::ErrorKind::TimedOut)), |_| Ok(0));
    assert_eq!(unreachable.unwrap_err().kind(), io::ErrorKind::TimedOut);
}

fn pings_drop_what_no_longer_answers(alive: &Server, gone: &Server) {
    let (answers, its_server) = answering();
    with_opened(alive, || Ok(answers), |_| Ok(0)).unwrap();
    with_opened(gone, || Ok(hung_up_connection()), |_| Ok(0)).unwrap();
    assert!(ping_once(), "the pings go on while connections are kept in front");
    its_server.join().unwrap();
    assert!(kept(alive), "a connection that answers the ping stays");
    assert!(!kept(gone), "one that does not is dropped");
    assert_eq!(pause(), PING);
    let busy = slot(alive.credentials.fingerprint);
    if let Some(connection) = lock(&busy).as_mut() {
        connection.limits.silence_ms = Some(9_000);
    }
    assert_eq!(pause(), Duration::from_secs(3), "a server that allows less silence");
    let held = lock(&busy);
    assert!(ping_once(), "a connection in use is passed over");
    drop(held);
    assert!(kept(alive));
}

fn leaving_the_front_closes_and_keeps_nothing(target: &Server) {
    set_front(false);
    assert!(pool().slots.is_empty(), "leaving the front closes every connection");
    assert_eq!(with_opened(target, || Ok(hung_up_connection()), |_| Ok(8)).unwrap(), 8);
    assert!(!kept(target), "nothing is kept behind the front");
    assert!(!ping_once(), "the pings end behind the front");
    assert!(!pool().pinging);
    set_front(true);
    assert!(pool().front);
}
