use std::io::{self, BufReader, Cursor, Read};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use ide_process::framing;
use ide_wire::{Call, Message};
use std::sync::Arc;

use ide_rpc::Transport;

use crate::connection::{Connection, NoCall};
use crate::hub::Hub;

/// How long a client has for its first call before the server hangs up.
const FIRST_CALL: Duration = Duration::from_secs(10);

/// Answers every client that connects to `listening`, on a thread of its own, as long as `listening` lives; a peer of
/// another user is turned away before it can say anything (E293). The network listener is separate, see
/// [`crate::net::Network::start`].
pub fn serve(listening: ide_wire::Listening, hub: Arc<Hub>) -> io::Result<()> {
    std::thread::Builder::new()
        .name("server-accept".into())
        .spawn(move || {
            for stream in listening.listener.incoming().flatten() {
                if !ide_wire::same_user(&stream).unwrap_or(false) {
                    continue;
                }
                let hub = Arc::clone(&hub);
                let greeting = std::thread::Builder::new().name("server-greet".into()).spawn(move || {
                    if let Err(error) = accept(&hub, stream, false) {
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

/// Reads the client's first call: an attach turns the connection into a terminal's byte stream, anything else starts
/// the framed conversation with that call as its first. A conversation `from_network` may not manage the server's
/// devices.
pub(crate) fn accept(hub: &Arc<Hub>, stream: UnixStream, from_network: bool) -> io::Result<()> {
    stream.set_read_timeout(Some(FIRST_CALL))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let Some(body) = framing::read(&mut reader)? else {
        return Ok(());
    };
    let early = reader.buffer().to_vec();
    drop(reader);
    stream.set_read_timeout(None)?;
    if let Ok(Message::Call {
        id,
        call: Call::Attach {
            id: terminal,
            columns,
            rows,
        },
    }) = Message::from_body(&body)
    {
        return hub.terminals().attach(id, terminal, (columns, rows), stream, early);
    }
    let input = Cursor::new(framing::frame(&body))
        .chain(Cursor::new(early))
        .chain(stream.try_clone()?);
    let input: Box<dyn Read + Send> = if from_network {
        Box::new(crate::net::Filter::new(input))
    } else {
        Box::new(input)
    };
    let connection = Connection::new(hub);
    let id = hub.add(Arc::clone(&connection));
    connection.attach(id, stream.try_clone()?);
    let receiver: Arc<dyn ide_rpc::Receiver<NoCall>> = connection;
    if let Err(error) = Transport::start(input, stream, receiver, "server", "client") {
        hub.remove(id);
        return Err(error);
    }
    Ok(())
}
