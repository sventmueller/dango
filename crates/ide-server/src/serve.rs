use std::io::{self, BufReader, Cursor, Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::Duration;

use ide_process::framing;
use ide_rpc::Transport;
use ide_server_common::seats::{Seat, Seats};
use ide_wire::{Call, Incoming, handover};

use crate::connection::{Connection, NoCall};
use crate::hub::Hub;
use crate::origin::Origin;

/// How long a client has for its first call before the server hangs up.
const FIRST_CALL: Duration = Duration::from_secs(10);

/// How many connections the local socket serves at once: the app holds one for its link and one for each terminal it
/// shows, the command line and the ssh bridge a few more, so only a runaway client comes near it.
const LOCAL_CONNECTIONS: usize = 256;

/// Answers every client that connects to `listening`, on a thread of its own, as long as `listening` lives; a peer of
/// another user is turned away before it can say anything (E293). The network listener is separate, see
/// [`crate::net::Network::start`].
pub fn serve(listening: ide_wire::Listening, hub: Arc<Hub>) -> io::Result<()> {
    serve_seated(listening, hub, Seats::new(LOCAL_CONNECTIONS))
}

/// [`serve`] with `seats` for the connections it serves at once; one over that is closed before it gets a thread.
fn serve_seated(listening: ide_wire::Listening, hub: Arc<Hub>, seats: Seats) -> io::Result<()> {
    std::thread::Builder::new()
        .name("server-accept".into())
        .spawn(move || {
            for stream in listening.listener.incoming().flatten() {
                if !ide_wire::same_user(&stream).unwrap_or(false) {
                    continue;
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
        Hub::broadcast(self, event);
    }

    fn accept(self: Arc<Self>, plain: UnixStream, origin: Origin, seat: Seat) -> io::Result<()> {
        accept(&self, plain, origin, seat)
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
        call: Ok(Call::Attach {
            id: terminal,
            columns,
            rows,
        }),
    } = Incoming::read(&body)
    {
        return hub
            .terminals()
            .attach(id, terminal, (columns, rows), (stream, seat), early);
    }
    let input = Cursor::new(framing::frame(&body))
        .chain(Cursor::new(early))
        .chain(stream.try_clone()?);
    let connection = Connection::new(hub, origin);
    connection.seat(seat);
    let id = hub.add(Arc::clone(&connection));
    connection.attach(id, stream.try_clone()?);
    let receiver: Arc<dyn ide_rpc::Receiver<NoCall>> = connection;
    if let Err(error) = Transport::start_joining(input, stream, receiver, "server", "client") {
        hub.remove(id);
        return Err(error);
    }
    Ok(())
}

/// A seat of its own, for tests that hand the hub a connection.
#[cfg(test)]
pub(crate) fn seat() -> Seat {
    Seats::new(1).take().expect("a free seat")
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use ide_server_client::{CallError, Client, handover};
    use ide_wire::ClientKind;

    use super::*;

    /// A server of this build is not taken for one of 1.0.48.
    #[test]
    fn a_server_of_this_build_refuses_the_hello_of_1_0_48() {
        let hub = crate::Hub::new("9.9.9", |_| {});
        let dir = ide_core::testing::Scratch::new("handover-new");
        let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        super::serve(endpoint.listen().unwrap(), hub).unwrap();
        let refused = handover::status(endpoint.connect().unwrap(), ClientKind::Mac, "1");
        assert!(matches!(refused, Err(CallError::Refused(_))), "{refused:?}");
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
