//! The server's network listener (docs/phase-22.md, E293): TLS on the loopback, for ssh tunnels, and on the tailnet,
//! never on every address; it runs only while a device is paired or a pairing code is open, and every connection
//! proves a paired device's key before it reaches the hub. The local socket stays as it is.

mod devices;
pub mod dial;
mod filter;
mod listen;

use std::io;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_wire::{Call, DeviceCredentials, NetworkState, Reply};
use ide_wire_net::admit::{Admission, Doorman};
use ide_wire_net::{Fingerprint, Key, ServerIdentity};

use crate::hub::Hub;
use devices::Book;
pub use dial::{Follow, Reached, Route, follow, keep, kept, pair, paired_over, reach};
pub(crate) use filter::Filter;
pub use ide_wire_net::Credentials;

/// How long a device has for the TLS handshake and its first frame.
const OPENING: Duration = Duration::from_secs(10);
/// How many openings run at once; more connections wait for none of them and are dropped.
const OPENINGS: usize = 16;
/// How often the listener looks for tailnet addresses that came or went, and codes that expired.
const LOOK: Duration = Duration::from_secs(5);

type Tls = (Arc<ide_wire_net::rustls::ServerConfig>, Fingerprint);

/// Why the listener has no TLS configuration, kept for every later use.
#[derive(Debug, Clone)]
enum TlsError {
    /// The server's certificate and key could be neither read nor made.
    Identity(Arc<io::Error>),
    /// rustls took no configuration with them.
    Config(ide_wire_net::rustls::Error),
}

impl std::fmt::Display for TlsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TlsError::Identity(error) => error.fmt(f),
            TlsError::Config(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for TlsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            TlsError::Identity(error) => Some(&**error),
            TlsError::Config(error) => Some(error),
        }
    }
}

/// The listener's state in the hub.
pub struct Network {
    dir: OnceLock<PathBuf>,
    book: OnceLock<Mutex<Book>>,
    tls: OnceLock<Result<Tls, TlsError>>,
    listeners: Mutex<listen::Listeners>,
    hub: OnceLock<Weak<Hub>>,
    live: Mutex<Vec<(String, UnixStream)>>,
    openings: AtomicUsize,
    loopback_only: AtomicBool,
}

impl Network {
    pub(crate) fn new() -> Network {
        Network {
            dir: OnceLock::new(),
            book: OnceLock::new(),
            tls: OnceLock::new(),
            listeners: Mutex::new(listen::Listeners::default()),
            hub: OnceLock::new(),
            live: Mutex::new(Vec::new()),
            openings: AtomicUsize::new(0),
            loopback_only: AtomicBool::new(false),
        }
    }

    /// Keeps the certificate, the devices and the settings in `dir` rather than in the data folder and listens on the
    /// loopback only; only before the server serves, as tests do.
    pub fn place(&self, dir: PathBuf) {
        let _ = self.dir.set(dir);
        // A test build listening on the tailnet makes the macOS firewall ask again after every build.
        self.loopback_only.store(true, Ordering::Relaxed);
    }

    fn dir(&self) -> &Path {
        self.dir
            .get_or_init(|| ide_core::paths::data_dir().join("server-network"))
    }

    fn book(&self) -> MutexGuard<'_, Book> {
        self.book
            .get_or_init(|| Mutex::new(Book::load(self.dir())))
            .lock_ignoring_poison()
    }

    /// The TLS configuration and the certificate's fingerprint, made on first use.
    fn tls(&self) -> Result<Tls, TlsError> {
        self.tls
            .get_or_init(|| {
                let identity =
                    ServerIdentity::load_or_create(self.dir()).map_err(|error| TlsError::Identity(Arc::new(error)))?;
                let config = ide_wire_net::server_config(&identity).map_err(TlsError::Config)?;
                Ok((config, identity.fingerprint()))
            })
            .clone()
    }

    /// Starts listening as the settings and the paired devices want, and keeps that up while `hub` lives; the process
    /// that serves the data folder calls it after [`crate::serve`], tests with a [`Network::place`]d folder.
    pub fn start(&self, hub: &Arc<Hub>) {
        let _ = self.hub.set(Arc::downgrade(hub));
        self.reconcile();
        let weak = Arc::downgrade(hub);
        let spawned = std::thread::Builder::new()
            .name("server-net-look".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(LOOK);
                    let Some(hub) = weak.upgrade() else { return };
                    hub.network().reconcile();
                }
            });
        if let Err(error) = spawned {
            ide_core::diag::report("server", format!("cannot follow the network: {error}"));
        }
    }

    fn addresses(&self) -> Vec<std::net::IpAddr> {
        let mut addresses = ide_wire::listen_addresses();
        if self.loopback_only.load(Ordering::Relaxed) {
            addresses.retain(std::net::IpAddr::is_loopback);
        }
        addresses
    }

    /// Binds and unbinds until the listener matches what is wanted now.
    fn reconcile(&self) {
        let Some(hub) = self.hub.get().cloned() else { return };
        let want = {
            let mut book = self.book();
            book.wants_listener().then(|| book.settings().port)
        };
        let want = want.and_then(|port| match self.tls() {
            Ok(_) => Some((self.addresses(), port)),
            Err(error) => {
                ide_core::diag::report("server", format!("no certificate for the network: {error}"));
                None
            }
        });
        self.listeners
            .lock_ignoring_poison()
            .reconcile(want, |listener, stop| listen::accept_loop(listener, stop, hub.clone()));
    }

    pub fn state(&self) -> NetworkState {
        let (settings, pairing) = {
            let mut book = self.book();
            (book.settings(), book.pairing())
        };
        NetworkState {
            settings,
            listening: self.listeners.lock_ignoring_poison().addresses(),
            fingerprint: self
                .tls()
                .map(|(_, fingerprint)| fingerprint.to_hex())
                .unwrap_or_default(),
            pairing,
        }
    }

    /// Answers a call about the network from a client of the local socket or the ssh bridge.
    pub(crate) fn answer(&self, call: Call) -> Reply {
        let reply = match call {
            Call::PairingCode => self.book().open_pairing().map(Reply::PairingCode),
            Call::Devices => Ok(Reply::Devices(self.book().devices())),
            Call::RevokeDevice { id } => self.revoke(&id),
            Call::Network => Ok(Reply::Network(self.state())),
            Call::SetNetwork(settings) => self.book().set_settings(settings).map(|()| Reply::Done),
            Call::PairDevice { name } => self.pair_caller(&name),
            Call::NotOverNetwork { call } => Ok(refused(&format!("{call} is not offered over the network"))),
            _ => Ok(refused("not a network call")),
        };
        self.reconcile();
        match reply {
            Ok(Reply::Done) => Reply::Network(self.state()),
            Ok(reply) => reply,
            Err(error) => refused(&error.to_string()),
        }
    }

    fn revoke(&self, id: &str) -> io::Result<Reply> {
        if !self.book().revoke(id)? {
            return Ok(refused(&format!("there is no device {id}")));
        }
        let mut live = self.live.lock_ignoring_poison();
        for (_, stream) in live.iter().filter(|(device, _)| device == id) {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        live.retain(|(device, _)| device != id);
        Ok(Reply::Devices(self.book().devices()))
    }

    fn pair_caller(&self, name: &str) -> io::Result<Reply> {
        let (_, fingerprint) = self.tls().map_err(io::Error::other)?;
        let (device, key) = self.book().kept(name)?;
        Ok(Reply::Paired(DeviceCredentials {
            device,
            key: key.to_hex(),
            fingerprint: fingerprint.to_hex(),
            port: self.book().settings().port,
        }))
    }

    /// Runs the opening of a connection the listener took, then hands a paired device's conversation to the hub.
    fn open(&self, hub: &Arc<Hub>, stream: std::net::TcpStream) {
        if self.openings.fetch_add(1, Ordering::AcqRel) >= OPENINGS {
            self.openings.fetch_sub(1, Ordering::AcqRel);
            return;
        }
        let admission = self
            .tls()
            .map_err(io::Error::other)
            .and_then(|(config, fingerprint)| ide_wire_net::admit::admit(stream, config, fingerprint, self, OPENING));
        self.openings.fetch_sub(1, Ordering::AcqRel);
        match admission {
            Ok(Admission::Device { id, plain }) => {
                self.track(&id, &plain);
                if let Err(error) = crate::serve::accept(hub, plain, true) {
                    ide_core::diag::report("server", format!("a device could not connect: {error}"));
                }
            }
            Ok(Admission::Paired { .. }) => self.reconcile(),
            Ok(Admission::Refused(reason)) => {
                ide_core::diag::report("server", format!("refused a network connection: {reason}"));
            }
            Err(error) => ide_core::diag::report("server", format!("a network connection failed: {error}")),
        }
    }

    /// Remembers the conversation of `device`, so revoking it ends the connection too, and forgets ended ones.
    fn track(&self, device: &str, plain: &UnixStream) {
        let mut live = self.live.lock_ignoring_poison();
        live.retain(|(_, stream)| !listen::has_ended(stream));
        if let Ok(clone) = plain.try_clone() {
            live.push((device.to_string(), clone));
        }
    }
}

impl Doorman for Network {
    fn key(&self, device: &str) -> Option<Key> {
        self.book().key(device)
    }

    fn attempt(&self) -> Option<String> {
        self.book().attempt()
    }

    fn paired(&self, name: &str) -> io::Result<(String, Key)> {
        self.book().add(name)
    }

    fn admitted(&self, device: &str) {
        self.book().seen(device);
    }
}

fn refused(reason: &str) -> Reply {
    Reply::Refused {
        reason: reason.to_string(),
    }
}
