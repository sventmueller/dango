//! The client's side: reach a server over the network, pair with it, or open a conversation as a paired device.

use std::io;
use std::net::{TcpStream, ToSocketAddrs};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use rustls::pki_types::ServerName;
use rustls::{ClientConnection, StreamOwned};

use crate::keys::{KeyPair, PublicKey, Secret};
use crate::opening::{
    Answer, NO_CODE, NO_OPENING, Next, Opening, PAIRING_LABEL, PROOF_LABEL, Pairing, UNPAIRED, proof,
};
use crate::tls::Shows;
use crate::{Credentials, Fingerprint, Key, Pin, read_frame, write_frame};

type Tls = StreamOwned<ClientConnection, TcpStream>;

/// A TLS session with a server, after the handshake, and the certificate it showed.
struct Dialed {
    stream: Tls,
    seen: Fingerprint,
    /// Whether the server asked for the device's certificate; see the crate's documentation for why nobody in between
    /// can hide that.
    takes_keys: bool,
}

impl Dialed {
    fn binding(&self, label: &str) -> io::Result<[u8; 32]> {
        crate::exporter(&self.stream.conn, label).map_err(io::Error::other)
    }

    fn ask(&mut self, opening: &Opening) -> io::Result<Answer> {
        write_frame(&mut self.stream, &opening.to_body())?;
        answer(&mut self.stream)
    }
}

/// Connects to `address` (`host:port`, a tailnet name or a local port of an ssh tunnel) and completes the handshake
/// within `timeout`, showing the certificate of `pair` to a server that asks; a certificate of the server other than
/// the pinned one fails with [`io::ErrorKind::PermissionDenied`].
fn dial(address: &str, pin: Pin, pair: Option<&KeyPair>, timeout: Duration) -> io::Result<Dialed> {
    let shows = Shows::new(pair.map(KeyPair::certified).transpose()?);
    let tcp = connect(address, timeout)?;
    tcp.set_read_timeout(Some(timeout))?;
    tcp.set_write_timeout(Some(timeout))?;
    let (config, verifier) = crate::tls::client_config(pin, std::sync::Arc::clone(&shows)).map_err(io::Error::other)?;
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
    Ok(Dialed {
        stream,
        seen,
        takes_keys: shows.was_asked(),
    })
}

fn too_old() -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, Refusal::TooOld)
}

fn pin_mismatch() -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, Refusal::OtherCertificate)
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
    let own = KeyPair::new()?;
    let mut dialed = dial(address, Pin::Pairing, Some(&own), timeout)?;
    if !dialed.takes_keys {
        return Err(too_old());
    }
    let (pairing, message) = Pairing::device(code, &dialed.binding(PAIRING_LABEL)?)?;
    let opening = Opening::Pair {
        name: name.to_string(),
        message,
    };
    let (message, confirmation) = match dialed.ask(&opening)? {
        Answer::Challenge { message, confirmation } => (message, confirmation),
        other => return Err(unexpected(other)),
    };
    let shared = pairing
        .finish(&message)
        .ok_or_else(|| invalid("a malformed pairing message"))?;
    let confirm = Opening::Confirm {
        confirmation: shared.confirmation(),
    };
    if !shared.is_confirmed_by(&confirmation) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, Refusal::WrongCode));
    }
    let seen = dialed.seen;
    let answer = dialed.ask(&confirm);
    let own = Credentials::of_pair(own, now(), seen);
    match answer {
        Ok(Answer::Registered { device, fingerprint }) if fingerprint == seen && device == own.device => Ok(own),
        Ok(Answer::Registered { .. }) => Err(pin_mismatch()),
        Ok(other) => Err(unexpected(other)),
        // The answer got lost, but the server may have registered the key, which a connection with it tells.
        Err(lost) => match open(address, &own, timeout) {
            Ok(_) => Ok(own),
            Err(_) => Err(lost),
        },
    }
}

/// Seconds since 1970.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Where a device keeps its credentials for one server, which several of its connections may change at once.
pub trait Keyring {
    /// What is kept now, `None` once the server was forgotten.
    fn read(&self) -> Option<Credentials>;
    /// Keeps `after` in place of `before`, for good once this returns; `false` when something else is kept by now.
    fn replace(&self, before: &Credentials, after: &Credentials) -> io::Result<bool>;
}

/// What a key pair proves its holder to be, which each has a list of its own at the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum As {
    Device,
    Server,
}

/// Opens a conversation with the server at `address` as the paired device of `credentials`: the end of a socket pair
/// that carries `ide-wire` frames from now on, as the local socket does. The key stays what it is.
pub fn open(address: &str, credentials: &Credentials, timeout: Duration) -> io::Result<UnixStream> {
    open_as(As::Device, address, credentials, timeout)
}

fn open_as(who: As, address: &str, credentials: &Credentials, timeout: Duration) -> io::Result<UnixStream> {
    let pin = Pin::Exactly(credentials.fingerprint);
    match &credentials.key {
        Secret::Shared(key) => Ok(prove(dial(address, pin, None, timeout)?, &credentials.device, key)?.0),
        Secret::Pair(pair) => connect_by(who, dial(address, pin, Some(pair), timeout)?, None),
    }
}

/// [`open`] with the credentials `kept`, which move to a new key pair on the way where the key is due for it at `now`,
/// in seconds since 1970.
///
/// The new pair is kept before the server hears of it. A shared key gives way in one connection, which shows the new
/// pair's certificate and proves the shared key; a pair that grew old names the new one in its own connection, and
/// gives way in the next one, which shows the new one. The server keeps the new key before it says so, and either side
/// lets go of the old key only once the new one was proven, so whatever ends in between, one of the two gets in.
pub fn open_kept(address: &str, kept: &dyn Keyring, now: u64, timeout: Duration) -> io::Result<UnixStream> {
    open_kept_as(As::Device, address, kept, now, timeout)
}

/// [`open_kept`] as another server, which the one at `address` looks up among the servers it knows and never among its
/// devices.
pub fn open_server_kept(address: &str, kept: &dyn Keyring, now: u64, timeout: Duration) -> io::Result<UnixStream> {
    open_kept_as(As::Server, address, kept, now, timeout)
}

fn open_kept_as(who: As, address: &str, kept: &dyn Keyring, now: u64, timeout: Duration) -> io::Result<UnixStream> {
    let held = read(kept)?;
    let (credentials, fresh) = if held.is_due(now) {
        with_next(kept, held, now)?
    } else {
        (held, false)
    };
    match open_moving(who, address, kept, (&credentials, fresh), timeout) {
        Err(refused) if is_unpaired(&refused) => {
            let again = read(kept)?;
            if again == credentials && !fresh {
                return Err(refused);
            }
            open_moving(who, address, kept, (&again, false), timeout)
        }
        done => done,
    }
}

/// [`open`] with `credentials`, taking the next step to their next key if there is one; the server cannot know one that
/// is `fresh`.
fn open_moving(
    who: As,
    address: &str,
    kept: &dyn Keyring,
    (credentials, fresh): (&Credentials, bool),
    timeout: Duration,
) -> io::Result<UnixStream> {
    let (Some(next), Some(moved)) = (&credentials.next, credentials.moved()) else {
        return open_as(who, address, credentials, timeout);
    };
    let pin = Pin::Exactly(credentials.fingerprint);
    match &credentials.key {
        Secret::Shared(key) => {
            let dialed = dial(address, pin, Some(&next.key), timeout)?;
            let (stream, enrolled) = prove(dialed, &credentials.device, key)?;
            if enrolled {
                settle(kept, credentials, &moved);
            }
            Ok(stream)
        }
        Secret::Pair(pair) => {
            if !fresh {
                match open_as(who, address, &moved, timeout) {
                    Ok(stream) => {
                        settle(kept, credentials, &moved);
                        return Ok(stream);
                    }
                    Err(error) if is_unpaired(&error) => {}
                    Err(error) => return Err(error),
                }
            }
            connect_by(who, dial(address, pin, Some(pair), timeout)?, Some(next.key.public()))
        }
    }
}

fn read(kept: &dyn Keyring) -> io::Result<Credentials> {
    kept.read()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "the server was forgotten"))
}

/// `credentials` with a new key pair under way, once that is kept, and whether it was made here; those another
/// connection kept meanwhile, and unchanged where nothing can be kept now.
fn with_next(kept: &dyn Keyring, credentials: Credentials, now: u64) -> io::Result<(Credentials, bool)> {
    let next = Next {
        key: KeyPair::new()?,
        made: now,
    };
    let moving = Credentials {
        next: Some(next),
        ..credentials.clone()
    };
    Ok(match kept.replace(&credentials, &moving) {
        Ok(true) => (moving, true),
        Ok(false) => (read(kept)?, false),
        Err(_) => (credentials, false),
    })
}

/// Lets go of the old key; where that cannot be kept, the next opening comes here again.
fn settle(kept: &dyn Keyring, credentials: &Credentials, moved: &Credentials) {
    let _ = kept.replace(credentials, moved);
}

/// Proves the shared `key` of `device` to the server of `dialed`; the conversation, and whether the key of the
/// certificate shown took its place.
fn prove(mut dialed: Dialed, device: &str, key: &Key) -> io::Result<(UnixStream, bool)> {
    let opening = Opening::Prove {
        device: device.to_string(),
        proof: proof(key, &dialed.binding(PROOF_LABEL)?),
    };
    match dialed.ask(&opening)? {
        Answer::Admitted => Ok((joined(dialed.stream)?, false)),
        Answer::Enrolled => Ok((joined(dialed.stream)?, true)),
        other => Err(unexpected(other)),
    }
}

/// Opens the conversation of `who` that showed its certificate to the server of `dialed`, which is to take `next` in
/// its place once it is shown that.
fn connect_by(who: As, mut dialed: Dialed, next: Option<PublicKey>) -> io::Result<UnixStream> {
    if !dialed.takes_keys {
        return Err(too_old());
    }
    let opening = match who {
        As::Device => Opening::Connect { next },
        As::Server => Opening::Server { next },
    };
    match dialed.ask(&opening)? {
        Answer::Admitted => joined(dialed.stream),
        other => Err(unexpected(other)),
    }
}

/// The end of a socket pair whose other end carries `stream` on.
fn joined(stream: Tls) -> io::Result<UnixStream> {
    let (mine, theirs) = UnixStream::pair()?;
    let StreamOwned { conn, sock } = stream;
    crate::pump(rustls::Connection::from(conn), sock, theirs)?;
    Ok(mine)
}

fn answer(stream: &mut Tls) -> io::Result<Answer> {
    let body = read_frame(stream)?.ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "the server hung up"))?;
    Answer::from_body(&body).ok_or_else(|| invalid("an answer that is none"))
}

/// Why a server and a device do not come together, where the user can do something about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The server does not know the device, or not by this key, as after it was revoked.
    Unpaired,
    /// The code entered is not the one the server shows.
    WrongCode,
    /// The server shows no code now: it expired, or too many tries spent it.
    NoCode,
    /// The server shows another certificate than the one paired with.
    OtherCertificate,
    /// The server knows no device keys yet.
    TooOld,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Refusal::Unpaired => UNPAIRED,
            Refusal::WrongCode => "the code is not the server's",
            Refusal::NoCode => NO_CODE,
            Refusal::OtherCertificate => "the server's certificate is not the one paired with",
            Refusal::TooOld => "the server is too old for this device's key",
        })
    }
}

impl std::error::Error for Refusal {}

/// The refusal `error` stands for, `None` for any other failure, such as a server out of reach.
pub fn refusal(error: &io::Error) -> Option<Refusal> {
    error.get_ref()?.downcast_ref().copied()
}

/// Whether `error` says that the server, whose certificate held, does not know the device or not by its key, as after
/// it was revoked.
pub fn is_unpaired(error: &io::Error) -> bool {
    refusal(error) == Some(Refusal::Unpaired)
}

fn unexpected(answer: Answer) -> io::Error {
    match answer {
        Answer::Refused { reason } if reason == UNPAIRED => {
            io::Error::new(io::ErrorKind::PermissionDenied, Refusal::Unpaired)
        }
        Answer::Refused { reason } if reason == NO_CODE => {
            io::Error::new(io::ErrorKind::PermissionDenied, Refusal::NoCode)
        }
        Answer::Refused { reason } if reason == NO_OPENING => too_old(),
        Answer::Refused { reason } => io::Error::new(io::ErrorKind::PermissionDenied, reason),
        _ => invalid("an unexpected answer"),
    }
}

fn invalid(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}
