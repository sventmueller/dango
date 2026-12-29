//! What another server gets for each call of the protocol (docs/phase-44.md, E635). The calls are those recorded, which
//! a new one has to join, so it is tried here before anybody can forget it.

#![expect(clippy::panic, reason = "test support: a failure is the test's report")]

use std::collections::BTreeSet;
use std::io::{BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use ide_core::testing::Scratch;
use ide_peering::wire::{Invitation, NOT_ALLOWED, Right, ServerGrant};
use ide_process::framing;
use ide_server::Hub;
use ide_server::net::NetworkCall;
use ide_wire::capability::SERVERS;
use ide_wire::{Answered, Call, ClientKind, Hello, Incoming, Listen, Message, NetworkSettings};
use ide_wire_net::dial::{Keyring, open_server_kept};
use ide_wire_net::{Credentials, KeyPair};
use serde_json::Value;

use crate::{enums, kinds, recorded};

const WAIT: Duration = Duration::from_secs(10);

struct Held(Credentials);

impl Keyring for Held {
    fn read(&self) -> Option<Credentials> {
        Some(self.0.clone())
    }

    fn replace(&self, _: &Credentials, _: &Credentials) -> std::io::Result<bool> {
        Ok(false)
    }
}

/// A server that the user connected with one that keeps nothing to itself, on the wire itself.
struct Foreign {
    stream: UnixStream,
    reader: BufReader<UnixStream>,
    last: i64,
}

impl Foreign {
    fn connect(hub: &std::sync::Arc<Hub>, dir: &Scratch) -> Foreign {
        hub.network().place(dir.path().join("net"));
        hub.network().start(hub);
        hub.network().answer(NetworkCall::Set(NetworkSettings {
            listen: Listen::Automatic,
            port: 0,
            local_network: false,
        }));
        let pair = KeyPair::new().unwrap();
        let other = Invitation {
            server: "ab".repeat(32),
            name: "other".into(),
            mac: false,
            public: pair.public().to_text(),
            addresses: Vec::new(),
        };
        let everything = ServerGrant {
            project: "p".into(),
            rights: vec![Right::State, Right::Work, Right::Orders, Right::Connectors],
        };
        hub.network().link(&other, vec![everything]).unwrap();
        let address = hub.network().await_server().remove(0);
        let (_, fingerprint) = hub.network().tls().unwrap();
        let now = ide_server::net::devices::now();
        let held = Held(Credentials::of_pair(pair, now, fingerprint));
        let stream = open_server_kept(&address, &held, now, WAIT).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let reader = BufReader::new(stream.try_clone().unwrap());
        Foreign {
            stream,
            reader,
            last: 0,
        }
    }

    /// The code `call` is refused with, or none where it is answered; an event in between fails the test.
    fn try_out(&mut self, call: Call) -> Option<String> {
        self.last += 1;
        let frame = Message::Call { id: self.last, call }.to_frame().unwrap();
        self.stream.write_all(&frame).unwrap();
        let body = framing::read(&mut self.reader).unwrap().unwrap();
        let Incoming::Reply {
            id,
            reply: Answered(answer),
        } = Incoming::read(&body)
        else {
            panic!("no answer: {}", String::from_utf8_lossy(&body));
        };
        assert_eq!(id, self.last);
        answer.err().map(|why| why.code)
    }
}

#[test]
fn another_server_is_refused_every_call_but_the_few_named_here() {
    let calls = kinds::calls();
    let tried: BTreeSet<_> = calls.keys().cloned().collect();
    let untried: Vec<_> = enums::methods().difference(&tried).cloned().collect();
    assert!(untried.is_empty(), "no recorded call has the methods {untried:?}");

    let dir = Scratch::new("protocol-foreign");
    let hub = Hub::new("9.9.9", |_| {});
    let mut foreign = Foreign::connect(&hub, &dir);
    let before = foreign.try_out(Call::Status);
    assert_eq!(before.as_deref(), Some(ide_wire::refusal::OUT_OF_TURN));
    assert_eq!(foreign.try_out(Call::Hello(Hello::new(ClientKind::Bridge, "1"))), None);
    for (method, call) in calls {
        let refused = foreign.try_out(call);
        let expected = (method != "connection/ping").then_some(NOT_ALLOWED);
        assert_eq!(refused.as_deref(), expected, "{method}");
    }

    for (file, texts) in recorded() {
        for text in texts {
            let Some(addon) = kinds::read(&file, &text).unwrap().needs else {
                continue;
            };
            let content: Value = serde_json::from_str(&text).unwrap();
            // What a server answers with is no call.
            let Some(method) = content["method"].as_str() else {
                continue;
            };
            let refused = foreign.try_out(Call::addon(&addon, &content).unwrap());
            let expected = match (file.as_str(), method) {
                // Its claim names a third server, which takes away even what was allowed.
                ("servers_asks", "offers") => None,
                // Which one is here is told whatever the user allows; there is none, and no move is awaited.
                ("servers_asks", "central") => None,
                // This server has no store, so it neither takes work nor knows of any.
                ("servers_asks", "work" | "look") => Some(ide_wire::refusal::UNKNOWN),
                _ => Some(NOT_ALLOWED),
            };
            assert_eq!(refused.as_deref(), expected, "{addon} in {file}: {text:.200}");
        }
    }
    let own = Call::addon(SERVERS, &ide_peering::wire::Ask::State { claim: None }).unwrap();
    assert_eq!(foreign.try_out(own), None, "what the user allowed is answered");
    assert_eq!(hub.clients().len(), 0, "it never was a client");
}
