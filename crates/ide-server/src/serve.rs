use std::io::{self, BufReader, Cursor, Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::Duration;

use ide_process::framing;
use ide_rpc::Transport;
use ide_server_common::seats::{Seat, Seats};
use ide_wire::{Call, Incoming, Reply, handover, refusal};

use crate::clients::Client;
use crate::connection::{Connection, NoCall};
use crate::hub::Hub;
use crate::origin::Origin;
use crate::terminals;

/// How long a client has for its first call before the server hangs up.
const FIRST_CALL: Duration = Duration::from_secs(10);

/// How many connections the local socket serves at once: the app holds one for its link and one for each terminal it
/// shows, the command line and the ssh bridge a few more, so only a runaway client comes near it.
const LOCAL_CONNECTIONS: usize = 256;

/// Answers every client that connects to `listening`, on a thread of its own, as long as `listening` lives; a peer of
/// another user is turned away before it can say anything. The network listener is separate, see
/// [`crate::net::Network::start`].
pub fn serve(listening: ide_wire::Listening, hub: Arc<Hub>) -> io::Result<()> {
    ide_core::open_files::raise();
    serve_seated(listening, hub, Seats::new(LOCAL_CONNECTIONS))
}

/// [`serve`] with `seats` for the connections it serves at once; one over that is closed before it gets a thread.
fn serve_seated(listening: ide_wire::Listening, hub: Arc<Hub>, seats: Seats) -> io::Result<()> {
    std::thread::Builder::new()
        .name("server-accept".into())
        .spawn(move || {
            let streams = ide_core::accept::connections(
                "taking local clients",
                || false,
                || listening.listener.accept().map(|(stream, _)| stream),
            );
            for stream in streams {
                match ide_wire::same_user(&stream) {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(why) => {
                        ide_core::diag::report("server", format!("refused a client whose user it cannot tell: {why}"));
                        continue;
                    }
                }
                let Some(seat) = seats.take() else {
                    drop(stream);
                    let most = seats.most();
                    ide_core::diag::report("server", format!("refused a client: {most} connections are served"));
                    continue;
                };
                let hub = Arc::clone(&hub);
                let greeting = std::thread::Builder::new().name("server-greet".into()).spawn(move || {
                    if let Err(error) = accept(&hub, stream, Origin::Local, seat) {
                        ide_core::diag::report("server", format!("a client could not connect: {error}"));
                    }
                });
                if let Err(error) = greeting {
                    ide_core::diag::report("server", format!("a client could not connect: {error}"));
                }
            }
        })?;
    Ok(())
}

impl ide_server_net::Host for Hub {
    fn network(&self) -> &crate::net::Network {
        Hub::network(self)
    }

    fn broadcast(&self, event: &ide_wire::Event) {
        self.connected().broadcast(event);
    }

    fn revoked(&self, device: &str) {
        self.terminals().close_of(device);
    }

    fn accept(self: Arc<Self>, plain: UnixStream, origin: Origin, seat: Seat) -> io::Result<()> {
        accept(&self, plain, origin, seat)
    }

    fn accept_server(self: Arc<Self>, server: String, plain: UnixStream, seat: Seat) -> io::Result<()> {
        crate::linked::accept(&self, server, plain, seat)
    }
}

/// Reads the client's first call: an attach turns the connection into a terminal's byte stream, anything else starts
/// the framed conversation with that call as its first, and a client of 1.0.48 is told that the versions differ. A
/// conversation of a network device may not manage the server's devices. The connection holds `seat` until it ends.
pub(crate) fn accept(hub: &Arc<Hub>, stream: UnixStream, origin: Origin, seat: Seat) -> io::Result<()> {
    stream.set_read_timeout(Some(FIRST_CALL))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let Some(body) = framing::read(&mut reader)? else {
        return Ok(());
    };
    let early = reader.buffer().to_vec();
    drop(reader);
    stream.set_read_timeout(None)?;
    if let Some(refusal) = handover::refusal_of(&body) {
        return (&stream).write_all(&refusal);
    }
    if let Incoming::Call {
        id,
        call:
            Ok(Call::Attach {
                id: terminal,
                columns,
                rows,
                frames,
            }),
    } = Incoming::read(&body)
    {
        if !may_attach(hub, &origin, terminal) {
            let why = crate::tabs::place::not_trusted();
            return terminals::refuse(id, &stream, Reply::refused_as(refusal::UNTRUSTED, why));
        }
        let asked = terminals::Asked {
            terminal,
            size: (columns, rows),
            frames,
        };
        return hub.terminals().attach(id, &asked, (stream, seat), early);
    }
    let input = Cursor::new(framing::frame(&body))
        .chain(Cursor::new(early))
        .chain(stream.try_clone()?);
    converse(hub, input, stream, (origin, seat)).map(drop)
}

/// Starts the framed conversation of a client from `origin` whose calls come from `input` and whose answers go to
/// `stream`.
pub(crate) fn converse(
    hub: &Arc<Hub>,
    input: impl Read + Send + 'static,
    stream: UnixStream,
    (origin, seat): (Origin, Seat),
) -> io::Result<Arc<Connection>> {
    let connection = Connection::new(hub, origin);
    connection.seat(seat);
    let client: Arc<dyn Client> = Arc::<Connection>::clone(&connection);
    let id = hub.connected().add(client);
    connection.attach(id, stream.try_clone()?);
    let receiver: Arc<dyn ide_rpc::Receiver<NoCall>> = Arc::<Connection>::clone(&connection);
    if let Err(error) = Transport::start_joining(input, stream, receiver, "server", "client") {
        hub.remove(id);
        return Err(error);
    }
    Ok(connection)
}

/// Whether a client from `origin` may type into `terminal`: a device that is not the user's Mac only where it may start
/// something as well.
fn may_attach(hub: &Hub, origin: &Origin, terminal: u64) -> bool {
    origin.is_the_users()
        || (hub.terminals().folder(terminal)).is_none_or(|folder| crate::tabs::place::may_run_in(hub.tabs(), &folder))
}

/// A seat of its own, for tests that hand the hub a connection.
#[cfg(test)]
pub(crate) fn seat() -> Seat {
    Seats::new(1).take().expect("a free seat")
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use ide_server_client::{CallError, handover};
    use ide_wire::ClientKind;

    use super::*;
    use crate::Client;

    #[test]
    fn a_server_of_this_build_refuses_the_hello_of_1_0_48() {
        let hub = crate::Hub::new("9.9.9", |_| {});
        let dir = ide_core::testing::Scratch::new("handover-new");
        let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        super::serve(endpoint.listen().unwrap(), hub).unwrap();
        let refused = handover::status(endpoint.connect().unwrap(), ClientKind::Mac, "1");
        assert!(matches!(refused, Err(CallError::Refused(_))), "{refused:?}");
    }

    fn attaching(hub: &Arc<Hub>, terminal: u64, kind: ide_wire::DeviceKind) -> Result<Call, ide_wire::Refusal> {
        let call = Call::Attach {
            id: terminal,
            columns: 48,
            rows: 30,
            frames: Some(ide_wire::Frames { history_bytes: 0 }),
        };
        let (server, mut client) = UnixStream::pair().unwrap();
        let asked = ide_wire::Message::Call {
            id: 1,
            call: call.clone(),
        };
        client.write_all(&asked.to_frame().unwrap()).unwrap();
        client.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let origin = Origin::Device(ide_server_common::origin::Peer {
            id: "d".into(),
            name: "n".into(),
            kind,
        });
        accept(hub, server, origin, seat()).unwrap();
        let body = framing::read(&mut BufReader::new(client)).unwrap().unwrap();
        match Incoming::read(&body) {
            Incoming::Reply { id: 1, reply } => reply.0.map(|_| call),
            other => panic!("no reply: {other:?}"),
        }
    }

    #[test]
    fn a_phone_joins_a_terminal_only_where_it_might_start_one() {
        use ide_wire::DeviceKind;
        let dir = ide_core::testing::Scratch::new("serve-trust");
        let hub = crate::Hub::new("9.9.9", |_| {});
        let opened = |name: &str, trusted: bool| {
            let folder = dir.path().join(name);
            std::fs::create_dir_all(&folder).unwrap();
            hub.tabs().list_for_test(&folder, trusted);
            let spec = ide_wire::TerminalSpec {
                program: ide_wire::TerminalProgram::Command {
                    program: "/bin/cat".into(),
                    args: Vec::new(),
                },
                cwd: folder,
                columns: 80,
                rows: 24,
                env: vec![("PATH".into(), "/usr/bin:/bin".into())],
                shell_integration: false,
                ssh_integration: false,
                scrollback: 100,
                name: None,
            };
            hub.terminals()
                .open(spec, &ide_thread::actor::Actor::of(ide_thread::actor::LOCAL))
                .unwrap()
                .id
        };
        // Each one listed starts the trust over, so the trusted one is last.
        let other = opened("other", false);
        let trusted = opened("trusted", true);
        assert!(attaching(&hub, trusted, DeviceKind::Phone).is_ok());
        let refused = attaching(&hub, other, DeviceKind::Phone).unwrap_err();
        assert!(refused.is(refusal::UNTRUSTED), "{refused:?}");
        assert!(attaching(&hub, other, DeviceKind::Mac).is_ok(), "the user's own Mac");
        for id in [trusted, other] {
            hub.terminals().close(id);
        }
    }

    #[test]
    fn a_client_over_the_sockets_seats_is_closed_and_a_seat_comes_back_when_its_client_goes() {
        let hub = crate::Hub::new("9.9.9", |_| {});
        let dir = ide_core::testing::Scratch::new("serve-seats");
        let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        serve_seated(endpoint.listen().unwrap(), Arc::clone(&hub), Seats::new(1)).unwrap();
        let first = Client::connect(&endpoint, ClientKind::Cli, "1").unwrap();
        let mut refused = endpoint.connect().unwrap();
        refused.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        assert_eq!(refused.read(&mut [0u8; 1]).unwrap(), 0, "the server closed it at once");
        let (gone, all_gone) = std::sync::mpsc::channel();
        let watched = Arc::downgrade(&hub);
        hub.on_clients(move || {
            if watched.upgrade().is_some_and(|hub| hub.clients().is_empty()) {
                let _ = gone.send(());
            }
        });
        drop(first);
        all_gone
            .recv_timeout(Duration::from_secs(10))
            .expect("the hub hears the client go");
        let again = Client::connect(&endpoint, ClientKind::Cli, "1").expect("the seat came back");
        assert!(again.is_open());
    }
}
