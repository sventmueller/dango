//! The server's side: the TLS handshake with a device and its first frame, which either proves a paired device's key
//! or pairs a new one.

use std::io;
use std::net::TcpStream;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::Duration;

use rustls::{ServerConfig, ServerConnection, StreamOwned};

use crate::opening::{Answer, Opening, PAIRING_LABEL, PROOF_LABEL, Pairing, Side, proof_holds};
use crate::{Credentials, Fingerprint, Key, read_frame, write_frame};

/// What the server knows of its devices and its pairing code.
pub trait Doorman: Send + Sync {
    /// The key of `device`, while it is paired.
    fn key(&self, device: &str) -> Option<Key>;
    /// The code a pairing must use, counting this as one of its few attempts; `None` while no pairing is open or
    /// the attempts are spent.
    fn attempt(&self) -> Option<String>;
    /// Keeps a device paired as `name`; its id and key.
    fn paired(&self, name: &str) -> io::Result<(String, Key)>;
    /// The paired `device` just connected.
    fn admitted(&self, device: &str);
}

/// How a connection's opening ended.
#[derive(Debug)]
pub enum Admission {
    /// A paired device proved its key; `plain` carries `ide-wire` frames from now on.
    Device { id: String, plain: UnixStream },
    /// A new device paired; its connection ended.
    Paired { id: String },
    /// The opening was refused, for this reason, which the device was told.
    Refused(String),
}

type Tls = StreamOwned<ServerConnection, TcpStream>;

/// Runs the TLS handshake on `tcp` with `config` and reads the device's first frame, all within `timeout`.
pub fn admit(
    tcp: TcpStream,
    config: Arc<ServerConfig>,
    fingerprint: Fingerprint,
    doorman: &dyn Doorman,
    timeout: Duration,
) -> io::Result<Admission> {
    tcp.set_read_timeout(Some(timeout))?;
    tcp.set_write_timeout(Some(timeout))?;
    let connection = ServerConnection::new(config).map_err(io::Error::other)?;
    let mut stream = StreamOwned::new(connection, tcp);
    while stream.conn.is_handshaking() {
        stream.conn.complete_io(&mut stream.sock)?;
    }
    let Some(body) = read_frame(&mut stream)? else {
        return Ok(Admission::Refused("the device hung up".to_string()));
    };
    match Opening::from_body(&body) {
        Some(Opening::Prove { device, proof }) => prove(stream, doorman, &device, &proof),
        Some(Opening::Pair { name, message }) => pair(stream, fingerprint, doorman, &name, &message),
        _ => refuse(stream, "the first frame must prove a device or pair one"),
    }
}

fn prove(mut stream: Tls, doorman: &dyn Doorman, device: &str, proof: &str) -> io::Result<Admission> {
    let binding = crate::exporter(&stream.conn, PROOF_LABEL).map_err(io::Error::other)?;
    let holds = doorman
        .key(device)
        .is_some_and(|key| proof_holds(&key, &binding, proof));
    if !holds {
        return refuse(stream, "this device is not paired with the server");
    }
    write_frame(&mut stream, &Answer::Admitted.to_body())?;
    doorman.admitted(device);
    let (mine, theirs) = UnixStream::pair()?;
    let StreamOwned { conn, sock } = stream;
    crate::pump(rustls::Connection::from(conn), sock, theirs)?;
    Ok(Admission::Device {
        id: device.to_string(),
        plain: mine,
    })
}

fn pair(
    mut stream: Tls,
    fingerprint: Fingerprint,
    doorman: &dyn Doorman,
    name: &str,
    message: &str,
) -> io::Result<Admission> {
    let Some(code) = doorman.attempt() else {
        return refuse(stream, "the server has no pairing code open");
    };
    let binding = crate::exporter(&stream.conn, PAIRING_LABEL).map_err(io::Error::other)?;
    let (pairing, mine) = Pairing::server(&code, &binding);
    let Some(shared) = pairing.finish(message) else {
        return refuse(stream, "a malformed pairing message");
    };
    let challenge = Answer::Challenge {
        message: mine,
        confirmation: shared.confirmation(Side::Server),
    };
    write_frame(&mut stream, &challenge.to_body())?;
    let confirmed = match read_frame(&mut stream)?.as_deref().and_then(Opening::from_body) {
        Some(Opening::Confirm { confirmation }) => shared.confirms(Side::Device, &confirmation),
        _ => false,
    };
    if !confirmed {
        return refuse(stream, "the code is wrong");
    }
    let (id, key) = doorman.paired(name)?;
    let paired = Answer::Paired(Credentials {
        device: id.clone(),
        key,
        fingerprint,
    });
    write_frame(&mut stream, &paired.to_body())?;
    close(stream);
    Ok(Admission::Paired { id })
}

fn refuse(mut stream: Tls, reason: &str) -> io::Result<Admission> {
    let answer = Answer::Refused {
        reason: reason.to_string(),
    };
    let _ = write_frame(&mut stream, &answer.to_body());
    close(stream);
    Ok(Admission::Refused(reason.to_string()))
}

fn close(mut stream: Tls) {
    stream.conn.send_close_notify();
    let _ = stream.conn.complete_io(&mut stream.sock);
    let _ = stream.sock.shutdown(std::net::Shutdown::Both);
}
