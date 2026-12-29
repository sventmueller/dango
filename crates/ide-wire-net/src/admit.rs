//! The server's side: the TLS handshake with a device and its first frames, which either prove a paired device's key,
//! replace it, or pair a new device.

use std::io;
use std::net::{IpAddr, TcpStream};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::Instant;

use rustls::{ServerConfig, ServerConnection, StreamOwned};

use crate::deadline::Timed;
use crate::keys::{DeviceKey, DeviceKeys, PublicKey};
use crate::opening::{Answer, NO_CODE, NO_OPENING, Opening, PAIRING_LABEL, PROOF_LABEL, Pairing, UNPAIRED};
use crate::{Fingerprint, read_frame, write_frame};

/// What the server knows of its devices and its pairing code.
pub trait Doorman: Send + Sync {
    /// The paired device whose present or next key `public` is.
    fn holder(&self, public: PublicKey) -> Option<String>;
    /// The keys `device` may prove itself with, while it is paired.
    fn keys(&self, device: &str) -> Option<DeviceKeys>;
    /// The code a pairing must use, counting this as one of its few attempts; `None` while no pairing is open or
    /// the attempts are spent.
    fn attempt(&self) -> Option<String>;
    /// Keeps a device paired as `name` with its own `public` key; its id.
    fn registered(&self, name: &str, public: PublicKey) -> io::Result<String>;
    /// Keeps `next`, which no other device has, beside `current`, by which `device` just proved itself, until the
    /// device proves `next`.
    fn enrolled(&self, device: &str, current: DeviceKey, next: PublicKey) -> io::Result<()>;
    /// The paired `device` just proved `key`; its next key takes the place of the present one by that.
    fn admitted(&self, device: &str, key: DeviceKey);
    /// Who lets other servers in; nobody where the server takes none.
    fn servers(&self) -> Option<&dyn ServerDoor> {
        None
    }
}

/// What the server knows of other servers, which no list of devices holds.
pub trait ServerDoor {
    /// Whether another server may come from `address`.
    fn takes(&self, address: IpAddr) -> bool;
    /// The connected server whose present or next key `public` is.
    fn holder(&self, public: PublicKey) -> Option<String>;
    /// Keeps `next` beside the present key of `server`, until the server proves it. One that cannot be kept is refused
    /// when it is shown, and the server comes by the present one again.
    fn enrolled(&self, server: &str, next: PublicKey);
    /// `server` just proved `key`.
    fn admitted(&self, server: &str, key: PublicKey);
}

/// How long an opening may take and what it may be.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// When the opening must be over, TLS included.
    pub until: Instant,
    /// Only a new device may pair, as the place is kept free for that.
    pub only_pairing: bool,
}

/// How a connection's opening ended.
#[derive(Debug)]
pub enum Admission {
    /// A paired device proved its key; `plain` carries `ide-wire` frames from now on.
    Device { id: String, plain: UnixStream },
    /// Another server proved its key; `plain` carries its calls from now on, which are not a device's.
    Server { id: String, plain: UnixStream },
    /// A new device paired; its connection ended.
    Paired { id: String },
    /// The opening was refused, for this reason, which the device was told.
    Refused(String),
}

type Tls = StreamOwned<ServerConnection, Timed<TcpStream>>;

/// Runs the TLS handshake on `tcp` with `config` and reads the device's first frames, all within `limits`.
pub fn admit(
    tcp: TcpStream,
    config: Arc<ServerConfig>,
    fingerprint: Fingerprint,
    doorman: &dyn Doorman,
    limits: Limits,
) -> io::Result<Admission> {
    let from = tcp.peer_addr()?.ip().to_canonical();
    let connection = ServerConnection::new(config).map_err(io::Error::other)?;
    let mut stream = StreamOwned::new(connection, Timed::new(tcp, limits.until));
    while stream.conn.is_handshaking() {
        stream.conn.complete_io(&mut stream.sock)?;
    }
    let shown = (stream.conn.peer_certificates())
        .and_then(<[_]>::first)
        .and_then(PublicKey::of_certificate);
    let Some(body) = read_frame(&mut stream)? else {
        return Ok(Admission::Refused("the device hung up".to_string()));
    };
    match (Opening::from_body(&body), shown) {
        (Some(Opening::Pair { name, message }), _) => pair(stream, fingerprint, doorman, &name, &message, shown),
        (Some(_), _) if limits.only_pairing => refuse(stream, "too many connections are opening"),
        (Some(Opening::Prove { device, proof }), _) => prove(stream, doorman, &device, &proof, shown),
        (Some(Opening::Connect { next }), Some(shown)) => connect(stream, doorman, shown, next),
        (Some(Opening::Server { next }), Some(shown)) => server(stream, doorman.servers(), (shown, from), next),
        _ => refuse(stream, NO_OPENING),
    }
}

fn binding(stream: &Tls, label: &str) -> io::Result<[u8; 32]> {
    crate::exporter(&stream.conn, label).map_err(io::Error::other)
}

/// Admits a device by its shared key, which the key it `shown` in the handshake replaces at once. Where that happened
/// before and the device did not hear of it, it comes in by that key.
fn prove(
    stream: Tls,
    doorman: &dyn Doorman,
    device: &str,
    proof: &str,
    shown: Option<PublicKey>,
) -> io::Result<Admission> {
    if let Some(shown) = shown.filter(|shown| doorman.holder(*shown).as_deref() == Some(device)) {
        return welcome(stream, doorman, device, DeviceKey::Public(shown), &Answer::Enrolled);
    }
    let binding = binding(&stream, PROOF_LABEL)?;
    let Some(keys) = doorman.keys(device).filter(|keys| keys.proven(&binding, proof)) else {
        return refuse(stream, UNPAIRED);
    };
    match shown {
        Some(shown) if doorman.enrolled(device, keys.current, shown).is_ok() => {
            welcome(stream, doorman, device, DeviceKey::Public(shown), &Answer::Enrolled)
        }
        _ => welcome(stream, doorman, device, keys.current, &Answer::Admitted),
    }
}

/// Admits the device that holds the key it `shown` in the handshake. A `next` key the server cannot keep is refused
/// when the device shows it, which then comes by the present one again.
fn connect(stream: Tls, doorman: &dyn Doorman, shown: PublicKey, next: Option<PublicKey>) -> io::Result<Admission> {
    let Some(device) = doorman.holder(shown) else {
        return refuse(stream, UNPAIRED);
    };
    let key = DeviceKey::Public(shown);
    if let Some(next) = next {
        let _ = doorman.enrolled(&device, key, next);
    }
    welcome(stream, doorman, &device, key, &Answer::Admitted)
}

/// Admits the server that holds the key it `shown` in the handshake and comes `from` where servers may.
fn server(
    stream: Tls,
    door: Option<&dyn ServerDoor>,
    (shown, from): (PublicKey, IpAddr),
    next: Option<PublicKey>,
) -> io::Result<Admission> {
    let Some(door) = door else {
        return refuse(stream, NO_OPENING);
    };
    if !door.takes(from) {
        return refuse(stream, "servers reach each other in the tailnet only");
    }
    let Some(id) = door.holder(shown) else {
        return refuse(stream, UNPAIRED);
    };
    if let Some(next) = next {
        door.enrolled(&id, next);
    }
    door.admitted(&id, shown);
    let plain = joined(stream, &Answer::Admitted)?;
    Ok(Admission::Server { id, plain })
}

/// Admits `device`, which proved `key`, with `answer`.
fn welcome(stream: Tls, doorman: &dyn Doorman, device: &str, key: DeviceKey, answer: &Answer) -> io::Result<Admission> {
    doorman.admitted(device, key);
    Ok(Admission::Device {
        id: device.to_string(),
        plain: joined(stream, answer)?,
    })
}

/// Says `answer` and carries `stream` on; the plain end of it.
fn joined(mut stream: Tls, answer: &Answer) -> io::Result<UnixStream> {
    write_frame(&mut stream, &answer.to_body())?;
    let (mine, theirs) = UnixStream::pair()?;
    let StreamOwned { conn, sock } = stream;
    crate::pump(rustls::Connection::from(conn), sock.into_inner(), theirs)?;
    Ok(mine)
}

fn pair(
    mut stream: Tls,
    fingerprint: Fingerprint,
    doorman: &dyn Doorman,
    name: &str,
    message: &str,
    shown: Option<PublicKey>,
) -> io::Result<Admission> {
    let Some(public) = shown else {
        return refuse(stream, "the device shows no key of its own");
    };
    let Some(code) = doorman.attempt() else {
        return refuse(stream, NO_CODE);
    };
    let binding = binding(&stream, PAIRING_LABEL)?;
    let (pairing, mine) = Pairing::server(&code, &binding)?;
    let Some(shared) = pairing.finish(message) else {
        return refuse(stream, "a malformed pairing message");
    };
    let challenge = Answer::Challenge {
        message: mine,
        confirmation: shared.confirmation(),
    };
    write_frame(&mut stream, &challenge.to_body())?;
    let confirmed = match read_frame(&mut stream)?.as_deref().and_then(Opening::from_body) {
        Some(Opening::Confirm { confirmation }) => shared.is_confirmed_by(&confirmation),
        _ => false,
    };
    if !confirmed {
        return refuse(stream, "the code is wrong");
    }
    let device = doorman.registered(name, public)?;
    let id = device.clone();
    write_frame(&mut stream, &Answer::Registered { device, fingerprint }.to_body())?;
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
    let _ = stream.sock.get().shutdown(std::net::Shutdown::Both);
}
