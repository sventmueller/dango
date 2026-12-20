use std::net::TcpListener;

use rustls::pki_types::ServerName;
use rustls::{ClientConnection, Connection, ServerConnection, StreamOwned};

use super::*;
use crate::{Pin, SERVER_NAME, ServerIdentity};

/// How long a test waits for what must come before it fails.
const WAIT: Duration = Duration::from_secs(20);

/// Two ends of one TLS connection over the loopback, after the handshake.
fn tls_pair(name: &str) -> ((Connection, TcpStream), (Connection, TcpStream)) {
    let dir = std::env::temp_dir().join(format!("wire-net-pump-{name}-{}", std::process::id()));
    let identity = ServerIdentity::load_or_create(&dir).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let dialed = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (accepted, _) = listener.accept().unwrap();
    let shows = crate::tls::Shows::new(None);
    let (config, _) = crate::tls::client_config(Pin::Exactly(identity.fingerprint()), shows).unwrap();
    let client = ClientConnection::new(config, ServerName::try_from(SERVER_NAME).unwrap()).unwrap();
    let server = ServerConnection::new(crate::server_config(&identity).unwrap()).unwrap();
    let shaking = std::thread::spawn(move || {
        let mut client = StreamOwned::new(client, dialed);
        client.write_all(b"!").unwrap();
        client
    });
    let mut server = StreamOwned::new(server, accepted);
    server.read_exact(&mut [0]).unwrap();
    let client = shaking.join().unwrap();
    (
        (Connection::from(client.conn), client.sock),
        (Connection::from(server.conn), server.sock),
    )
}

/// The plain end of `tls` over `tcp`, pumped with `patience`.
fn pumped((tls, tcp): (Connection, TcpStream), patience: Patience) -> UnixStream {
    let (mine, theirs) = UnixStream::pair().unwrap();
    start(tls, tcp, theirs, patience).unwrap();
    mine.set_read_timeout(Some(WAIT)).unwrap();
    mine
}

const BRIEF: Duration = Duration::from_millis(50);

#[test]
fn a_direction_nobody_reads_does_not_stop_the_other() {
    let (one, two) = tls_pair("directions");
    let (mut one, mut two) = (pumped(one, PATIENCE), pumped(two, PATIENCE));
    const MANY: usize = 4 << 20;
    let mut writer = one.try_clone().unwrap();
    let writing = std::thread::spawn(move || writer.write_all(&vec![7; MANY]).unwrap());
    let mut first = [0];
    two.read_exact(&mut first).unwrap();
    for word in [b"stop", b"ping"] {
        two.write_all(word).unwrap();
        let mut heard = [0; 4];
        one.read_exact(&mut heard).unwrap();
        assert_eq!(&heard, word, "while the other direction stands still");
    }
    let mut rest = vec![0; MANY - 1];
    two.read_exact(&mut rest).unwrap();
    assert!(rest.iter().all(|byte| *byte == 7), "and loses nothing");
    writing.join().unwrap();
}

#[test]
fn a_side_that_sent_its_last_still_hears_the_other() {
    let (one, two) = tls_pair("half");
    let (mut one, mut two) = (pumped(one, PATIENCE), pumped(two, PATIENCE));
    one.write_all(b"last").unwrap();
    one.shutdown(Shutdown::Write).unwrap();
    let mut heard = Vec::new();
    two.read_to_end(&mut heard).unwrap();
    assert_eq!(heard, b"last");
    two.write_all(b"answer").unwrap();
    drop(two);
    let mut heard = Vec::new();
    one.read_to_end(&mut heard).unwrap();
    assert_eq!(heard, b"answer");
}

#[test]
fn what_was_sent_before_the_local_end_went_away_still_goes_out() {
    let (one, two) = tls_pair("gone");
    let (mut one, mut two) = (pumped(one, PATIENCE), pumped(two, PATIENCE));
    let writing = std::thread::spawn(move || one.write_all(&vec![3; 1 << 20]).unwrap());
    let mut heard = Vec::new();
    two.read_to_end(&mut heard).unwrap();
    assert_eq!(heard.len(), 1 << 20);
    writing.join().unwrap();
}

#[test]
fn a_network_that_takes_nothing_ends_the_connection() {
    let (one, _silent) = tls_pair("stalled");
    let patience = Patience {
        stalled: BRIEF,
        linger: WAIT * 10,
    };
    let mut one = pumped(one, patience);
    let mut writer = one.try_clone().unwrap();
    let writing = std::thread::spawn(move || while writer.write_all(&[1; 64 * 1024]).is_ok() {});
    // Linux resets a local socket that closes with bytes unread.
    let ended = one.read_to_end(&mut Vec::new());
    assert!(
        matches!(&ended, Ok(0))
            || (ended.as_ref()).is_err_and(|error| error.kind() == std::io::ErrorKind::ConnectionReset),
        "the end shows at the local side: {ended:?}"
    );
    writing.join().unwrap();
}

#[test]
fn a_half_ended_conversation_nobody_goes_on_with_ends() {
    let (one, _silent) = tls_pair("linger");
    let patience = Patience {
        stalled: WAIT * 10,
        linger: BRIEF,
    };
    let mut one = pumped(one, patience);
    one.shutdown(Shutdown::Write).unwrap();
    let mut heard = Vec::new();
    assert_eq!(one.read_to_end(&mut heard).unwrap(), 0);
}

#[test]
fn a_quiet_conversation_both_sides_keep_open_goes_on() {
    let (one, two) = tls_pair("quiet");
    let patience = Patience {
        stalled: Duration::ZERO,
        linger: Duration::ZERO,
    };
    let joined = |(tls, tcp): (Connection, TcpStream)| Joined {
        tls,
        tcp,
        plain: UnixStream::pair().unwrap().0,
        inward: Vec::new(),
        outward: Vec::new(),
        network_ended: false,
        local_ended: false,
        local_deaf: false,
        said_goodbye: false,
        written: Instant::now(),
        moved: Instant::now(),
        patience,
    };
    let mut one = joined(one);
    one.flush_network().unwrap();
    assert_eq!(
        one.patience_left(Instant::now() + WAIT).unwrap(),
        None,
        "silence is not for the pump to judge"
    );
    one.network_ended = true;
    assert!(one.patience_left(Instant::now() + WAIT).is_err());
    drop(two);
}

#[test]
fn the_system_asks_after_a_peer_that_says_nothing_on_both_sides() {
    use rustix::net::sockopt::{socket_keepalive, tcp_keepcnt, tcp_keepidle, tcp_keepintvl};
    let (one, two) = tls_pair("keepalive");
    let sockets = [one.1.try_clone().unwrap(), two.1.try_clone().unwrap()];
    let _ends = (pumped(one, PATIENCE), pumped(two, PATIENCE));
    for socket in &sockets {
        assert!(socket_keepalive(socket).unwrap());
        let asks = (
            tcp_keepidle(socket).unwrap(),
            tcp_keepintvl(socket).unwrap(),
            tcp_keepcnt(socket).unwrap(),
        );
        assert_eq!(asks, KEEPALIVE);
    }
}
