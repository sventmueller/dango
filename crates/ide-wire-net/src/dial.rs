//! The client's side: reach a server over the network, pair with it, or open a conversation as a paired device.

use std::io;
use std::net::{TcpStream, ToSocketAddrs};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use rustls::pki_types::ServerName;
use rustls::{ClientConnection, StreamOwned};

use crate::opening::{Answer, Opening, PAIRING_LABEL, PROOF_LABEL, Pairing, Side, proof};
use crate::{Credentials, Fingerprint, Pin, read_frame, write_frame};

type Tls = StreamOwned<ClientConnection, TcpStream>;

/// A TLS session with a server, after the handshake, and the certificate it showed.
struct Dialed {
    stream: Tls,
    seen: Fingerprint,
}

/// Connects to `address` (`host:port`, a tailnet name or a local port of an ssh tunnel) and completes the handshake
/// within `timeout`; a certificate other than the pinned one fails with [`io::ErrorKind::PermissionDenied`].
fn dial(address: &str, pin: Pin, timeout: Duration) -> io::Result<Dialed> {
    let tcp = connect(address, timeout)?;
    tcp.set_read_timeout(Some(timeout))?;
    tcp.set_write_timeout(Some(timeout))?;
    let (config, verifier) = client_config(pin)?;
    let name = ServerName::try_from(crate::SERVER_NAME).map_err(io::Error::other)?;
    let connection = ClientConnection::new(config, name).map_err(io::Error::other)?;
    let mut stream = StreamOwned::new(connection, tcp);
    while stream.conn.is_handshaking() {
        if let Err(error) = stream.conn.complete_io(&mut stream.sock) {
            return Err(match verifier.seen() {
                Some(seen) if matches!(pin, Pin::Exactly(pinned) if pinned != seen) => pin_mismatch(),
                _ => error,
            });
        }
    }
    let seen = verifier
        .seen()
        .ok_or_else(|| io::Error::other("the server showed no certificate"))?;
    Ok(Dialed { stream, seen })
}

fn client_config(
    pin: Pin,
) -> io::Result<(
    std::sync::Arc<rustls::ClientConfig>,
    std::sync::Arc<crate::tls::PinVerifier>,
)> {
    crate::client_config(pin).map_err(io::Error::other)
}

fn pin_mismatch() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "the server's certificate is not the one paired with",
    )
}

fn connect(address: &str, timeout: Duration) -> io::Result<TcpStream> {
    let mut last = io::Error::new(io::ErrorKind::NotFound, format!("{address} names no address"));
    for candidate in address.to_socket_addrs()? {
        match TcpStream::connect_timeout(&candidate, timeout) {
            Ok(stream) => return Ok(stream),
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// Pairs with the server at `address` using the `code` it shows, as the device called `name`; what the client keeps
/// from then on. A wrong code fails with [`io::ErrorKind::PermissionDenied`].
pub fn pair(address: &str, code: &str, name: &str, timeout: Duration) -> io::Result<Credentials> {
    let Dialed { mut stream, seen } = dial(address, Pin::Pairing, timeout)?;
    let binding = crate::exporter(&stream.conn, PAIRING_LABEL).map_err(io::Error::other)?;
    let (pairing, message) = Pairing::device(code, &binding);
    let opening = Opening::Pair {
        name: name.to_string(),
        message,
    };
    write_frame(&mut stream, &opening.to_body())?;
    let (message, confirmation) = match answer(&mut stream)? {
        Answer::Challenge { message, confirmation } => (message, confirmation),
        other => return Err(unexpected(other)),
    };
    let shared = pairing
        .finish(&message)
        .ok_or_else(|| invalid("a malformed pairing message"))?;
    if !shared.confirms(Side::Server, &confirmation) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the code is not the server's",
        ));
    }
    let confirm = Opening::Confirm {
        confirmation: shared.confirmation(Side::Device),
    };
    write_frame(&mut stream, &confirm.to_body())?;
    match answer(&mut stream)? {
        Answer::Paired(credentials) if credentials.fingerprint == seen => Ok(credentials),
        Answer::Paired(_) => Err(pin_mismatch()),
        other => Err(unexpected(other)),
    }
}

/// Opens a conversation with the server at `address` as the paired device of `credentials`: the end of a socket pair
/// that carries `ide-wire` frames from now on, as the local socket does.
pub fn open(address: &str, credentials: &Credentials, timeout: Duration) -> io::Result<UnixStream> {
    let Dialed { mut stream, .. } = dial(address, Pin::Exactly(credentials.fingerprint), timeout)?;
    let binding = crate::exporter(&stream.conn, PROOF_LABEL).map_err(io::Error::other)?;
    let opening = Opening::Prove {
        device: credentials.device.clone(),
        proof: proof(&credentials.key, &binding),
    };
    write_frame(&mut stream, &opening.to_body())?;
    match answer(&mut stream)? {
        Answer::Admitted => {}
        other => return Err(unexpected(other)),
    }
    let (mine, theirs) = UnixStream::pair()?;
    let StreamOwned { conn, sock } = stream;
    crate::pump(rustls::Connection::from(conn), sock, theirs)?;
    Ok(mine)
}

fn answer(stream: &mut Tls) -> io::Result<Answer> {
    let body = read_frame(stream)?.ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "the server hung up"))?;
    Answer::from_body(&body).ok_or_else(|| invalid("an answer that is none"))
}

fn unexpected(answer: Answer) -> io::Error {
    match answer {
        Answer::Refused { reason } => io::Error::new(io::ErrorKind::PermissionDenied, reason),
        _ => invalid("an unexpected answer"),
    }
}

fn invalid(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}
