//! The server's network listener (docs/phase-22.md, E293): TLS on the loopback, for ssh tunnels, on the tailnet and,
//! where the user turned it on, in the local network (E499), never on every address; it runs only while a device is paired or a pairing code is open, and every connection
//! proves a paired device's key before it reaches the hub. The local socket stays as it is. Beside it the client's side
//! of a remote server ([`dial`]) and the devices a Mac asks for on an iPhone's behalf ([`grant`]).

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

pub mod devices;
pub mod dial;
pub mod directory;
pub mod grant;
mod listen;
mod servers;
pub mod slots;

use std::io;
use std::net::TcpListener;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::{Duration, Instant};

use ide_core::LockIgnoringPoison;
use ide_wire::{
    Allowance, DeviceInfo, DeviceKind, DeviceList, EnrolledDevice, Event, Listen, NetworkSettings, NetworkState, Reply,
    refusal,
};
use ide_wire_net::admit::{Admission, Doorman, Limits, ServerDoor};
use ide_wire_net::{DeviceKey, DeviceKeys, Fingerprint, ServerIdentity};

use devices::Book;
pub use dial::{
    ACCOUNT, Follow, Kept, Reached, Route, change, confirmed_over, follow, keep, kept, pair, paired_over, reach,
    readable,
};
use ide_server_common::origin::Origin;
use ide_server_common::roster::Roster;
use ide_server_common::seats::{Seat, Seats};
pub use ide_wire_net::{Credentials, KeyPair, PublicKey};
pub use servers::INVITED;

/// How long a device has until it is admitted or paired, the TLS handshake included.
const OPENING: Duration = Duration::from_secs(10);
/// How often the listener looks for tailnet addresses that came or went, and codes that expired.
const LOOK: Duration = Duration::from_secs(5);

/// The hub as its listener reaches it.
pub trait Host: Send + Sync + 'static {
    /// The listener the hub keeps.
    fn network(&self) -> &Network;
    /// Tells every client of the hub `event`.
    fn broadcast(&self, event: &Event);
    /// The user took the access of `device`, whose connections are gone; what it left running on the server goes too.
    fn revoked(&self, device: &str);
    /// Hands the hub the conversation of a device the listener admitted, which holds `seat` until it ends.
    fn accept(self: Arc<Self>, plain: UnixStream, origin: Origin, seat: Seat) -> io::Result<()>;
    /// Hands the hub the conversation of the connected server `server`, which is no client of the hub.
    fn accept_server(self: Arc<Self>, server: String, plain: UnixStream, seat: Seat) -> io::Result<()>;
}

/// A client's call about the listener and the devices paired with it.
#[derive(Debug, Clone, PartialEq)]
pub enum NetworkCall {
    Devices,
    PairingCode,
    Enroll {
        name: String,
        public: String,
        kind: DeviceKind,
        /// The lapsed devices whose place it takes.
        replaces: Vec<String>,
        allowed: Option<Allowance>,
    },
    Revoke {
        id: String,
    },
    Status,
    Set(NetworkSettings),
}

pub type Tls = (Arc<ide_wire_net::rustls::ServerConfig>, Fingerprint);

/// Why the listener has no TLS configuration.
#[derive(Debug)]
pub enum TlsError {
    /// The server's certificate and key could be neither read nor made.
    Identity(io::Error),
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
            TlsError::Identity(error) => Some(error),
            TlsError::Config(error) => Some(error),
        }
    }
}

/// The listener's state in the hub.
pub struct Network {
    dir: OnceLock<PathBuf>,
    book: OnceLock<Mutex<Book>>,
    tls: Mutex<Option<Tls>>,
    listeners: Mutex<listen::Listeners>,
    hub: OnceLock<Weak<dyn Host>>,
    live: Mutex<Vec<(String, UnixStream)>>,
    slots: slots::Slots,
    loopback_only: AtomicBool,
    directory: OnceLock<Mutex<directory::Directory>>,
    /// Until when a server that was invited may come.
    awaited: Mutex<Option<Instant>>,
    /// The list of devices as the clients know it.
    listed: Roster<DeviceInfo>,
}

impl Network {
    #[expect(clippy::new_without_default, reason = "one network per hub, made by the hub")]
    pub fn new() -> Network {
        Network {
            dir: OnceLock::new(),
            book: OnceLock::new(),
            tls: Mutex::new(None),
            listeners: Mutex::new(listen::Listeners::default()),
            hub: OnceLock::new(),
            live: Mutex::new(Vec::new()),
            slots: slots::Slots::default(),
            loopback_only: AtomicBool::new(false),
            directory: OnceLock::new(),
            awaited: Mutex::new(None),
            listed: Roster::default(),
        }
    }

    /// Keeps the certificate, the devices and the settings in `dir` rather than in the data folder and listens on the
    /// loopback only; only before the server serves, as tests do.
    pub fn place(&self, dir: PathBuf) {
        let _ = self.dir.set(dir);
        // A test build listening on the tailnet makes the macOS firewall ask again after every build.
        self.loopback_only.store(true, Ordering::Relaxed);
    }

    /// Undoes what [`Network::place`] does to the networks, for a test over two machines.
    #[doc(hidden)]
    pub fn leave_loopback(&self) {
        self.loopback_only.store(false, Ordering::Relaxed);
    }

    /// Whether [`Network::place`] keeps it off every network but the loopback.
    fn is_apart(&self) -> bool {
        self.loopback_only.load(Ordering::Relaxed)
    }

    fn dir(&self) -> &Path {
        self.dir
            .get_or_init(|| ide_core::paths::data_dir().join("server-network"))
    }

    /// The book of the paired devices, read from the folder on first use.
    pub fn book(&self) -> MutexGuard<'_, Book> {
        self.book
            .get_or_init(|| Mutex::new(Book::load(self.dir())))
            .lock_ignoring_poison()
    }

    /// The conversations of the devices, each under the id of its device.
    fn live(&self) -> MutexGuard<'_, Vec<(String, UnixStream)>> {
        self.live.lock_ignoring_poison()
    }

    /// The TLS configuration and the certificate's fingerprint, made on first use; what failed is tried again at the
    /// next one.
    pub fn tls(&self) -> Result<Tls, TlsError> {
        let mut kept = self.tls.lock_ignoring_poison();
        if let Some(tls) = &*kept {
            return Ok(tls.clone());
        }
        let identity = ServerIdentity::load_or_create(self.dir()).map_err(TlsError::Identity)?;
        let config = ide_wire_net::server_config(&identity).map_err(TlsError::Config)?;
        Ok(kept.insert((config, identity.fingerprint())).clone())
    }

    /// Starts listening as the settings and the paired devices want, and keeps that up while `hub` lives; the process
    /// that serves the data folder calls it after it serves the local socket, tests with a [`Network::place`]d folder.
    pub fn start<H: Host>(&self, hub: &Arc<H>) {
        let host: Arc<dyn Host> = Arc::clone(hub) as Arc<dyn Host>;
        let _ = self.hub.set(Arc::downgrade(&host));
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
        let local_network = self.book().settings().local_network;
        let mut addresses = ide_wire::listen_addresses(local_network);
        if self.is_apart() {
            addresses.retain(std::net::IpAddr::is_loopback);
        }
        addresses
    }

    /// Tells the clients where the list of devices shows something else than they know.
    fn tell_changes(&self) {
        self.tell(self.listed.look(|| self.book().devices()));
    }

    fn tell(&self, news: Option<u64>) {
        if let (Some(revision), Some(hub)) = (news, self.hub.get().and_then(Weak::upgrade)) {
            hub.broadcast(&Event::DevicesChanged { revision });
        }
    }

    fn asked(&self) -> DeviceList {
        let (revision, devices, news) = self.listed.ask(|| self.book().devices());
        self.tell(news);
        DeviceList { revision, devices }
    }

    /// Binds and unbinds until the listener matches what is wanted now.
    fn reconcile(&self) {
        let Some(hub) = self.hub.get().cloned() else { return };
        let live = self.connected();
        if let Err(error) = self.book().lapse(&live) {
            ide_core::diag::report("server", format!("cannot keep the devices: {error}"));
        }
        self.see_servers();
        self.tell_changes();
        let for_servers = self.wants_servers();
        let want = {
            let mut book = self.book();
            book.wants_listener(for_servers).then(|| book.settings().port)
        };
        let want = want.and_then(|port| match self.tls() {
            Ok(_) => Some((self.addresses(), port)),
            Err(error) => {
                ide_core::diag::report("server", format!("no certificate for the network: {error}"));
                None
            }
        });
        self.listeners.lock_ignoring_poison().reconcile(want, |listener, stop| {
            accept_loop(listener, stop, hub.clone(), Seats::new(CONNECTIONS));
        });
    }

    fn listening(&self) -> Vec<String> {
        self.listeners.lock_ignoring_poison().addresses()
    }

    pub fn state(&self) -> NetworkState {
        let (settings, pairing, revoked) = {
            let mut book = self.book();
            (book.settings(), book.pairing(), book.revoked())
        };
        NetworkState {
            settings,
            listening: self.listening(),
            fingerprint: self
                .tls()
                .map(|(_, fingerprint)| fingerprint.to_hex())
                .unwrap_or_default(),
            pairing,
            revoked,
        }
    }

    /// Answers a call about the network from a client of the local socket or the ssh bridge.
    pub fn answer(&self, call: NetworkCall) -> Reply {
        let reply = match call {
            NetworkCall::PairingCode => self.book().open_pairing().map(Reply::PairingCode),
            NetworkCall::Devices => Ok(Reply::Devices(self.asked())),
            NetworkCall::Revoke { id } => self.revoke(&id),
            NetworkCall::Status => Ok(Reply::Network(self.state())),
            NetworkCall::Set(settings) if matches!(settings.listen, Listen::Unknown(_)) => {
                let why = "the server knows no such way to listen";
                Ok(Reply::refused_as(refusal::MALFORMED, why))
            }
            NetworkCall::Set(settings) => {
                let kept = self.book().set_settings(settings);
                self.reconcile();
                kept.map(|()| Reply::Network(self.state()))
            }
            NetworkCall::Enroll {
                name,
                public,
                kind,
                replaces,
                allowed,
            } => self.enroll_device(&name, (&public, kind), &replaces, allowed.as_ref()),
        };
        self.reconcile();
        reply.unwrap_or_else(|error| Reply::refused(error.to_string()))
    }

    /// Takes the access of device `id` and ends its connections and terminals, those of one that is already gone from
    /// the book as well.
    fn revoke(&self, id: &str) -> io::Result<Reply> {
        let known = self.book().revoke(id);
        let mut ended = false;
        self.live().retain(|(device, stream)| {
            let its = device == id;
            if its {
                let _ = stream.shutdown(std::net::Shutdown::Both);
                ended = true;
            }
            !its
        });
        if let Some(hub) = self.hub.get().and_then(Weak::upgrade) {
            hub.revoked(id);
        }
        if !known? && !ended {
            return Ok(Reply::refused_as(refusal::GONE, format!("there is no device {id}")));
        }
        Ok(Reply::Done)
    }

    /// Registers the device `name` of that key and kind. A Mac asks for itself over a connection that is trusted anyway;
    /// for any other a revocation counts, looked up under the lock that registers it.
    fn enroll_device(
        &self,
        name: &str,
        (public, kind): (&str, DeviceKind),
        replaces: &[String],
        allowed: Option<&Allowance>,
    ) -> io::Result<Reply> {
        let Some(public) = PublicKey::from_text(public) else {
            return Ok(Reply::refused_as(refusal::MALFORMED, "not a public key"));
        };
        let (_, fingerprint) = self.tls().map_err(io::Error::other)?;
        let (device, port) = {
            let mut book = self.book();
            book.read_again()?;
            if kind != DeviceKind::Mac && book.is_barred(public, allowed) {
                let why = "the user took this device's access";
                return Ok(Reply::refused_as(refusal::REVOKED, why));
            }
            let device = book.register(name, public, kind, replaces)?;
            (device, book.settings().port)
        };
        Ok(Reply::Enrolled(EnrolledDevice {
            device,
            fingerprint: fingerprint.to_hex(),
            port,
        }))
    }

    /// Runs the opening of a connection the listener took on `seat`, then hands a paired device's conversation to the
    /// hub.
    pub fn open<H: Host + ?Sized>(&self, hub: &Arc<H>, stream: std::net::TcpStream, seat: Seat) {
        self.open_by(hub, (stream, seat), self);
    }

    pub fn open_by<H: Host + ?Sized>(
        &self,
        hub: &Arc<H>,
        (stream, seat): (std::net::TcpStream, Seat),
        doorman: &dyn Doorman,
    ) {
        let until = Instant::now() + OPENING;
        let Ok(peer) = stream.peer_addr() else { return };
        let pairing = self.book().pairing().is_some();
        let Some(slot) = self.slots.take(peer.ip(), pairing) else {
            return;
        };
        let limits = Limits {
            until,
            only_pairing: slot.only_pairing(),
        };
        let admission = self
            .tls()
            .map_err(io::Error::other)
            .and_then(|(config, fingerprint)| ide_wire_net::admit::admit(stream, config, fingerprint, doorman, limits));
        drop(slot);
        match admission {
            Ok(Admission::Device { id, plain }) => {
                if let Err(error) = self.let_in(hub, &id, plain, seat) {
                    ide_core::diag::report("server", format!("a device could not connect: {error}"));
                }
            }
            Ok(Admission::Server { id, plain }) => {
                if let Err(error) = self.let_server_in(hub, &id, plain, seat) {
                    ide_core::diag::report("server", format!("another server could not connect: {error}"));
                }
            }
            Ok(Admission::Paired { .. }) => self.reconcile(),
            Ok(Admission::Refused(reason)) => {
                ide_core::diag::report("server", format!("refused a network connection: {reason}"));
            }
            Err(error) => ide_core::diag::report("server", format!("a network connection failed: {error}")),
        }
    }

    /// Hands the conversation of `device` to the hub unless it was revoked since it proved its key: the connection is
    /// listed first and the book asked after that, so a revocation finds either the one or the other.
    fn let_in<H: Host + ?Sized>(&self, hub: &Arc<H>, device: &str, plain: UnixStream, seat: Seat) -> io::Result<()> {
        self.track(device, &plain)?;
        let Some(peer) = self.book().peer(device) else {
            let _ = plain.shutdown(std::net::Shutdown::Both);
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "it was revoked meanwhile",
            ));
        };
        Arc::clone(hub).accept(plain, Origin::Device(peer), seat)
    }

    /// Remembers the conversation of `device`, so revoking it ends the connection too, and forgets ended ones.
    pub fn track(&self, device: &str, plain: &UnixStream) -> io::Result<()> {
        let stream = plain.try_clone()?;
        let mut live = self.live();
        live.retain(|(_, stream)| !listen::has_ended(stream));
        live.push((device.to_string(), stream));
        Ok(())
    }

    /// How many conversations with devices and servers are open.
    #[cfg(any(test, feature = "testing"))]
    pub fn live_for_test(&self) -> usize {
        self.connected().len()
    }

    /// The admission slots of the listener's connections.
    #[cfg(any(test, feature = "testing"))]
    pub fn slots(&self) -> &slots::Slots {
        &self.slots
    }

    fn connected(&self) -> Vec<String> {
        let mut live = self.live();
        live.retain(|(_, stream)| !listen::has_ended(stream));
        live.iter().map(|(device, _)| device.clone()).collect()
    }
}

impl Doorman for Network {
    fn holder(&self, public: PublicKey) -> Option<String> {
        self.book().holder(public)
    }

    fn keys(&self, device: &str) -> Option<DeviceKeys> {
        self.book().keys(device)
    }

    fn attempt(&self) -> Option<String> {
        self.book().attempt()
    }

    fn registered(&self, name: &str, public: PublicKey) -> io::Result<String> {
        let mut book = self.book();
        let id = book.register(name, public, DeviceKind::Phone, &[])?;
        book.spend_code();
        Ok(id)
    }

    fn enrolled(&self, device: &str, current: DeviceKey, next: PublicKey) -> io::Result<()> {
        self.book().enroll(device, current, next)
    }

    fn admitted(&self, device: &str, key: DeviceKey) {
        self.book().admitted(device, key);
        self.tell_changes();
    }

    fn servers(&self) -> Option<&dyn ServerDoor> {
        Some(self)
    }
}

/// How many connections one listener serves at once, from the opening to the end of the conversation: a Mac holds one
/// for its link and one for each terminal it shows, an iPhone one, so only a flood comes near it.
const CONNECTIONS: usize = 256;

/// Takes connections at `listener` until `stop`, each opened on a thread of its own while `seats` has room; one over
/// that is closed before its TLS handshake, and its device dials again later.
fn accept_loop(listener: TcpListener, stop: Arc<AtomicBool>, hub: Weak<dyn Host>, seats: Seats) {
    let spawned = std::thread::Builder::new()
        .name("server-net-accept".into())
        .spawn(move || {
            let streams = ide_core::accept::connections(
                "taking network connections",
                || stop.load(Ordering::Acquire),
                || listener.accept().map(|(stream, _)| stream),
            );
            for stream in streams {
                let Some(hub) = hub.upgrade() else { return };
                let Some(seat) = seats.take() else {
                    drop(stream);
                    let most = seats.most();
                    ide_core::diag::report("server", format!("refused a network connection: {most} are served"));
                    continue;
                };
                let opened = std::thread::Builder::new()
                    .name("server-net-open".into())
                    .spawn(move || hub.network().open(&hub, stream, seat));
                if let Err(error) = opened {
                    ide_core::diag::report("server", format!("cannot open a network connection: {error}"));
                }
            }
        });
    if let Err(error) = spawned {
        ide_core::diag::report("server", format!("cannot take network connections: {error}"));
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::net::TcpStream;

    use ide_server_common::origin::Origin;
    use ide_server_common::seats::Seat;

    use super::*;

    /// A hub that has its network and takes no conversation.
    struct Hub(Network);

    impl Host for Hub {
        fn network(&self) -> &Network {
            &self.0
        }

        fn broadcast(&self, _: &ide_wire::Event) {}

        fn revoked(&self, _: &str) {}

        fn accept(self: Arc<Self>, _: UnixStream, _: Origin, _: Seat) -> std::io::Result<()> {
            Ok(())
        }

        fn accept_server(self: Arc<Self>, _: String, _: UnixStream, _: Seat) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_connection_over_the_listeners_seats_is_closed_before_it_gets_a_thread() {
        let dir = ide_core::testing::Scratch::new("server-net-seats");
        let hub = Hub(Network::new());
        hub.0.place(dir.path().to_path_buf());
        let hub: Arc<dyn Host> = Arc::new(hub);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        accept_loop(listener, Arc::clone(&stop), Arc::downgrade(&hub), Seats::new(1));
        // Its opening waits for a TLS hello that never comes and holds the only seat meanwhile.
        let opening = TcpStream::connect(address).unwrap();
        let mut refused = TcpStream::connect(address).unwrap();
        refused.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut byte = [0u8; 1];
        assert_eq!(refused.read(&mut byte).unwrap(), 0, "the listener closed it at once");
        drop(opening);
        stop.store(true, Ordering::Release);
        let _ = TcpStream::connect(address);
    }
}
