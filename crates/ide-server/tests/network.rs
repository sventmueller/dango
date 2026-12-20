//! The network listener on 127.0.0.1: pairing by code, devices proving their key over TLS with a pinned certificate,
//! and everything else refused.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test support: a failure is the test's report"
)]

use std::io::{ErrorKind, Read as _, Write as _};
use std::sync::Arc;
use std::time::Duration;

use ide_server::{Client, Hub};
use ide_wire::{Call, ClientKind, DeviceKind, DeviceList, Endpoint, Listen, NetworkSettings, NetworkState, Reply};
use ide_wire_net::{Credentials, Fingerprint, Key, KeyPair, Secret};

const WAIT: Duration = Duration::from_secs(5);

struct Server {
    dir: ide_core::testing::Scratch,
    endpoint: Endpoint,
    _hub: Arc<Hub>,
    local: Client,
}

impl Server {
    /// A server with its network folder in a scratch folder, listening at a free port once something wants it.
    fn start() -> Server {
        let dir = ide_core::testing::Scratch::new("server-network");
        let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        let hub = Hub::new("9.9.9", |_| {});
        hub.network().place(dir.path().join("net"));
        ide_server::serve(endpoint.listen().unwrap(), Arc::clone(&hub)).unwrap();
        hub.network().start(&hub);
        let local = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
        let free = NetworkSettings {
            listen: Listen::Automatic,
            port: 0,
        };
        local.call(Call::SetNetwork(free), WAIT).unwrap();
        Server {
            dir,
            endpoint,
            _hub: hub,
            local,
        }
    }

    fn state(&self) -> NetworkState {
        let Reply::Network(state) = self.local.call(Call::Network, WAIT).unwrap() else {
            panic!("no network state");
        };
        state
    }

    /// The listener's IPv4 loopback address.
    fn address(&self) -> String {
        self.state()
            .listening
            .into_iter()
            .find(|address| address.starts_with("127.0.0.1:"))
            .expect("the listener takes the loopback")
    }

    fn code(&self) -> String {
        let Reply::PairingCode(code) = self.local.call(Call::PairingCode, WAIT).unwrap() else {
            panic!("no code");
        };
        code.code
    }

    /// Pairs a device through the local socket, which the server trusts.
    fn device(&self, name: &str) -> Credentials {
        ide_server::net::paired_over(&self.local, name).unwrap().0
    }
}

#[test]
fn nothing_listens_until_a_device_pairs_or_a_code_is_open() {
    let server = Server::start();
    assert!(server.state().listening.is_empty());
    server.code();
    let listening = server.state().listening;
    assert!(!listening.is_empty());
    assert!(
        listening.iter().all(|address| {
            let ip = address.parse::<std::net::SocketAddr>().unwrap().ip();
            ip.is_loopback() || ide_wire::is_tailnet(ip)
        }),
        "never every address: {listening:?}"
    );
}

#[test]
fn a_device_pairs_with_the_code_and_then_connects_with_its_key() {
    let server = Server::start();
    let code = server.code();
    let address = server.address();
    let credentials = ide_server::net::pair(&address, &code, "Test iPhone").unwrap();
    assert_eq!(credentials.fingerprint.to_hex(), server.state().fingerprint);
    let Secret::Pair(pair) = &credentials.key else {
        panic!("the device makes its own key");
    };
    let book = std::fs::read_to_string(server.dir.path().join("net/devices.json")).unwrap();
    assert!(
        book.contains(&pair.public().to_text()),
        "the server keeps the public key only: {book}"
    );
    let device = Client::remote(&address, &credentials, ClientKind::Phone, "1").unwrap();
    let Reply::Status(status) = device.call(Call::Status, WAIT).unwrap() else {
        panic!("no status");
    };
    assert!(status.clients.iter().any(|client| client.kind == ClientKind::Phone));
    let Reply::Devices(DeviceList { devices, .. }) = server.local.call(Call::Devices, WAIT).unwrap() else {
        panic!("no devices");
    };
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].name, "Test iPhone");
    assert!(devices[0].seen_ms.is_some());
}

#[test]
fn a_wrong_code_pairs_nothing_and_the_code_is_spent_after_a_few_tries() {
    let server = Server::start();
    let code = server.code();
    let address = server.address();
    let wrong = if code == "000000" { "111111" } else { "000000" };
    let error = ide_server::net::pair(&address, wrong, "Thief").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    assert_eq!(
        ide_wire_net::dial::refusal(&error),
        Some(ide_wire_net::dial::Refusal::WrongCode)
    );
    for _ in 0..5 {
        let _ = ide_server::net::pair(&address, wrong, "Thief");
    }
    assert!(
        ide_server::net::pair(&address, &code, "Late").is_err(),
        "the right code no longer works once its attempts are spent"
    );
    let Reply::Devices(DeviceList { devices, .. }) = server.local.call(Call::Devices, WAIT).unwrap() else {
        panic!("no devices");
    };
    assert!(devices.is_empty());
}

#[test]
fn an_unpaired_device_is_refused() {
    let server = Server::start();
    let paired = server.device("Mac");
    let address = server.address();
    let stranger = Credentials::shared("0123456789abcdef".into(), Key::new().unwrap(), paired.fingerprint);
    let error = Client::remote(&address, &stranger, ClientKind::Phone, "1")
        .err()
        .unwrap();
    assert_eq!(unreachable(error), ErrorKind::PermissionDenied);
    let forged = Credentials {
        key: Secret::Pair(KeyPair::new().unwrap()),
        ..paired
    };
    let error = Client::remote(&address, &forged, ClientKind::Phone, "1").err().unwrap();
    assert_eq!(
        unreachable(error),
        ErrorKind::PermissionDenied,
        "a paired id with another key"
    );
}

#[test]
fn plain_text_without_tls_gets_no_answer() {
    let server = Server::start();
    server.device("Mac");
    let mut stream = std::net::TcpStream::connect(server.address()).unwrap();
    stream.set_read_timeout(Some(WAIT)).unwrap();
    let hello = ide_wire::Message::Call {
        id: 1,
        call: Call::Hello(ide_wire::Hello::new(ClientKind::Mac, "1")),
    };
    stream.write_all(&hello.to_frame()).unwrap();
    let mut answer = Vec::new();
    let _ = stream.read_to_end(&mut answer);
    assert!(!String::from_utf8_lossy(&answer).contains("welcome"));
}

#[test]
fn a_server_with_another_certificate_is_refused_by_the_pin() {
    let server = Server::start();
    let paired = server.device("Mac");
    let wrong_pin = Credentials {
        fingerprint: Fingerprint([0x5a; 32]),
        ..paired
    };
    let error = Client::remote(&server.address(), &wrong_pin, ClientKind::Mac, "1")
        .err()
        .unwrap();
    assert_eq!(unreachable(error), ErrorKind::PermissionDenied);
}

#[test]
fn a_revoked_device_loses_its_connection_and_cannot_come_back() {
    let server = Server::start();
    let keeps = server.device("Mac");
    let revoked = server.device("Old iPhone");
    let address = server.address();
    let connected = Client::remote(&address, &revoked, ClientKind::Phone, "1").unwrap();
    server
        .local
        .call(
            Call::RevokeDevice {
                id: revoked.device.clone(),
            },
            WAIT,
        )
        .unwrap();
    let deadline = std::time::Instant::now() + WAIT;
    while connected.is_open() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!connected.is_open());
    assert!(Client::remote(&address, &revoked, ClientKind::Phone, "1").is_err());
    assert!(Client::remote(&address, &keeps, ClientKind::Mac, "1").is_ok());
}

#[test]
fn a_device_over_the_network_may_not_pair_others_or_change_the_listener() {
    let server = Server::start();
    let credentials = server.device("Mac");
    let device = Client::remote(&server.address(), &credentials, ClientKind::Mac, "1").unwrap();
    for call in [
        Call::EnrollDevice {
            name: "Another".into(),
            public: KeyPair::new().unwrap().public().to_text(),
            kind: DeviceKind::Mac,
            replaces: Vec::new(),
            allowed: None,
        },
        Call::PairingCode,
        Call::Network,
    ] {
        assert!(
            matches!(device.call(call, WAIT), Err(ide_server::CallError::Refused(_))),
            "a management call over the network"
        );
    }
}

#[test]
fn reach_goes_direct_first_and_reports_unreachable_without_a_way() {
    let server = Server::start();
    let credentials = server.device("Mac");
    let address = server.address();
    let store = ide_secrets::Memory::default();
    ide_server::net::keep(&store, "kiri", &credentials).unwrap();
    let kept = ide_server::net::Kept::new(&store, "kiri");
    match ide_server::net::reach(std::slice::from_ref(&address), Some(&kept), None, ClientKind::Mac, "1") {
        ide_server::net::Reached::Connected { route, .. } => {
            assert_eq!(route, ide_server::net::Route::Direct(address));
        }
        ide_server::net::Reached::OtherVersion(why) => panic!("another version: {why}"),
        ide_server::net::Reached::Unreachable(why) => panic!("not reached: {why}"),
    }
    let nowhere = ["127.0.0.1:1".to_string()];
    assert!(matches!(
        ide_server::net::reach(&nowhere, Some(&kept), None, ClientKind::Mac, "1"),
        ide_server::net::Reached::Unreachable(_)
    ));
}

#[test]
fn reach_says_that_the_server_forgot_the_device_once_the_bridge_answers() {
    let server = Server::start();
    let credentials = server.device("Mac");
    server.device("Another");
    let address = server.address();
    let store = ide_secrets::Memory::default();
    ide_server::net::keep(&store, "kiri", &credentials).unwrap();
    let revoke = Call::RevokeDevice { id: credentials.device };
    server.local.call(revoke, WAIT).unwrap();
    let kept = ide_server::net::Kept::new(&store, "kiri");
    let reached = ide_server::net::reach(
        &[address],
        Some(&kept),
        Some(&|| server.endpoint.connect()),
        ClientKind::Bridge,
        "1",
    );
    let ide_server::net::Reached::Connected { route, unpaired, .. } = reached else {
        panic!("the bridge reaches it");
    };
    assert!(route == ide_server::net::Route::Bridge && unpaired);
    let paired_anew = server.device("Mac");
    ide_server::net::keep(&store, "kiri", &paired_anew).unwrap();
    kept.forget_refused().unwrap();
    assert_eq!(
        ide_server::net::kept(&store, "kiri"),
        Some(paired_anew),
        "what was paired meanwhile is not what the server refused"
    );
}

/// A store whose reads take long, so others come between one and what the reader does with it.
#[derive(Default)]
struct Slow(ide_secrets::Memory);

impl ide_secrets::SecretStore for Slow {
    fn get(&self, account: &str) -> Result<Option<String>, ide_secrets::SecretError> {
        let read = self.0.get(account);
        for _ in 0..200 {
            let _ = self.0.has(account);
        }
        read
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), ide_secrets::SecretError> {
        self.0.set(account, secret)
    }

    fn delete(&self, account: &str) -> Result<(), ide_secrets::SecretError> {
        self.0.delete(account)
    }

    fn turn(&self, account: &str) -> ide_secrets::Turn<'_> {
        self.0.turn(account)
    }
}

#[test]
fn of_two_connections_that_move_a_macs_key_at_once_one_gets_its_way() {
    use ide_wire_net::dial::Keyring as _;
    let pin = ide_wire_net::Fingerprint::from_hex(&"00".repeat(32)).unwrap();
    let made = || ide_wire_net::Credentials::of_pair(KeyPair::new().unwrap(), 1, pin);
    for _ in 0..50 {
        let store = Slow::default();
        let before = made();
        ide_server::net::keep(&store, "kiri", &before).unwrap();
        let start = std::sync::Barrier::new(2);
        let kept: Vec<_> = std::thread::scope(|scope| {
            let moves = [made(), made()].map(|after| {
                let (store, before, start) = (&store, &before, &start);
                scope.spawn(move || {
                    let keyring = ide_server::net::Kept::new(store, "kiri");
                    start.wait();
                    keyring.replace(before, &after).unwrap().then_some(after)
                })
            });
            (moves.into_iter()).filter_map(|moved| moved.join().unwrap()).collect()
        });
        assert_eq!(kept.len(), 1, "both were told their key is kept");
        assert_eq!(ide_server::net::kept(&store, "kiri").as_ref(), kept.first());
    }
}

/// The kind of the error that kept a client from reaching the server.
fn unreachable(error: ide_server::ConnectError) -> ErrorKind {
    match error {
        ide_server::ConnectError::Unreachable(error) => error.kind(),
        other => panic!("not refused on the way in: {other}"),
    }
}
