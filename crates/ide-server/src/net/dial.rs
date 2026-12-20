//! The client's side of a remote server: the direct network connection first, the ssh bridge next, and otherwise
//! "not reachable", after which the caller falls back to iCloud.

use std::cell::RefCell;
use std::io;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ide_secrets::{SecretError, SecretStore};
use ide_wire::{Call, ClientKind, DeviceKind, Reply};
use ide_wire_net::dial::Keyring;
use ide_wire_net::{Credentials, Fingerprint, KeyPair, Secret};

use crate::{Client, ConnectError};

/// How long a direct connection may take until the server admitted the device.
const DIAL: Duration = Duration::from_secs(4);
/// How long the server may take to pair the caller over a trusted connection.
const ASK: Duration = Duration::from_secs(5);
/// The longest wait between two attempts to reach a server.
const MOST_PATIENT: Duration = Duration::from_secs(30);
/// How often a follower checks that its connection still carries messages.
const CHECK: Duration = Duration::from_secs(1);
/// The prefix of a server's keychain account; the rest names the server.
const ACCOUNT: &str = "server-network:";

/// Which way a client reached a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// Over the network, at this address.
    Direct(String),
    /// Over the ssh bridge.
    Bridge,
}

/// How an attempt to reach a server ended.
pub enum Reached {
    Connected {
        client: Client,
        route: Route,
        /// The server admits the kept credentials no more, as after it forgot the device; [`Kept::forget_refused`]
        /// lets go of them.
        unpaired: bool,
    },
    /// The server answers but is of another version, as [`ConnectError::is_of_another_version`] says, whatever the way.
    OtherVersion(ConnectError),
    /// Neither way answered, for this reason; the caller falls back to iCloud.
    Unreachable(String),
}

impl Client {
    /// Connects over the network to the server at `address` (a tailnet name or address with its port, or a local
    /// port of an ssh tunnel) as the paired device of `credentials`, and introduces itself as `kind` at `version`.
    pub fn remote(
        address: &str,
        credentials: &Credentials,
        kind: ClientKind,
        version: &str,
    ) -> Result<Client, ConnectError> {
        Client::reach(|| ide_wire_net::dial::open(address, credentials, DIAL), kind, version)
    }

    /// [`Client::remote`] with the credentials `kept`, which move to a new key pair on the way when they are due.
    fn remote_kept(address: &str, kept: &dyn Keyring, kind: ClientKind, version: &str) -> Result<Client, ConnectError> {
        let open = || ide_wire_net::dial::open_kept(address, kept, super::devices::now(), DIAL);
        Client::reach(open, kind, version)
    }
}

/// Pairs with the server at `address` with the `code` it shows, as the device called `name`.
pub fn pair(address: &str, code: &str, name: &str) -> io::Result<Credentials> {
    ide_wire_net::dial::pair(address, code, name, DIAL)
}

/// Pairs the caller, a Mac, itself through `client`, a connection the server trusts already, such as the ssh bridge,
/// so later connections can go over the network without a code; the credentials and the port the server listens at.
/// The key pair is made here.
pub fn paired_over(client: &Client, name: &str) -> io::Result<(Credentials, u16)> {
    let pair = KeyPair::new()?;
    let call = Call::EnrollDevice {
        name: name.to_string(),
        public: pair.public().to_text(),
        kind: DeviceKind::Mac,
        replaces: Vec::new(),
        allowed: None,
    };
    let Reply::Enrolled(enrolled) = trusted(client, call)? else {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "no device"));
    };
    let credentials = Credentials::of_pair(pair, super::devices::now(), pin(&enrolled.fingerprint)?);
    Ok((credentials, enrolled.port))
}

/// Registers the key pair of `held` again through `client`, a connection the server trusts already, so a server that
/// knows this device from before kinds were kept learns that it is a Mac (E468); whether `held` stays in use, which a
/// shared key does not.
pub fn confirmed_over(client: &Client, name: &str, held: &Credentials) -> io::Result<bool> {
    let Secret::Pair(pair) = &held.key else {
        return Ok(false);
    };
    let call = Call::EnrollDevice {
        name: name.to_string(),
        public: pair.public().to_text(),
        kind: DeviceKind::Mac,
        replaces: Vec::new(),
        allowed: None,
    };
    match trusted(client, call)? {
        Reply::Enrolled(_) => Ok(true),
        _ => Err(io::Error::new(io::ErrorKind::InvalidData, "no device")),
    }
}

fn trusted(client: &Client, call: Call) -> io::Result<Reply> {
    (client.call(call, ASK)).map_err(|error| io::Error::new(io::ErrorKind::PermissionDenied, error))
}

fn pin(fingerprint: &str) -> io::Result<Fingerprint> {
    Fingerprint::from_hex(fingerprint).ok_or_else(|| io::Error::other("a malformed pin"))
}

/// Reaches a server in the order the owner set: each of `addresses` directly with the credentials `kept`, then
/// `bridge`, which opens the ssh bridge and yields the end of its socket pair.
pub fn reach(
    addresses: &[String],
    kept: Option<&dyn Keyring>,
    bridge: Option<&dyn Fn() -> io::Result<UnixStream>>,
    kind: ClientKind,
    version: &str,
) -> Reached {
    let mut why = String::from("the server is paired with no way to reach it");
    let mut unpaired = false;
    if let Some(kept) = kept {
        for address in addresses {
            match Client::remote_kept(address, kept, kind.clone(), version) {
                Ok(client) => {
                    return Reached::Connected {
                        client,
                        route: Route::Direct(address.clone()),
                        unpaired: false,
                    };
                }
                Err(error) if error.is_of_another_version() => return Reached::OtherVersion(error),
                Err(error) => {
                    unpaired |=
                        matches!(&error, ConnectError::Unreachable(error) if ide_wire_net::dial::is_unpaired(error));
                    why = format!("{address}: {error}");
                }
            }
        }
    }
    if let Some(bridge) = bridge {
        match Client::reach(bridge, kind, version) {
            Ok(client) => {
                return Reached::Connected {
                    client,
                    route: Route::Bridge,
                    unpaired,
                };
            }
            Err(error) if error.is_of_another_version() => return Reached::OtherVersion(error),
            Err(error) => why = format!("ssh bridge: {error}"),
        }
    }
    Reached::Unreachable(why)
}

/// Keeps the credentials for the server called `server` in `store`, the keychain on the Mac.
pub fn keep(store: &dyn SecretStore, server: &str, credentials: &Credentials) -> Result<(), SecretError> {
    let text = serde_json::to_string(credentials).unwrap_or_default();
    store.set(&format!("{ACCOUNT}{server}"), &text)
}

/// The credentials kept for the server called `server`.
pub fn kept(store: &dyn SecretStore, server: &str) -> Option<Credentials> {
    let text = store.get(&format!("{ACCOUNT}{server}")).ok()??;
    serde_json::from_str(&text).ok()
}

/// Keeps `after`, or nothing, for the server called `server` in place of `before`, in one turn with everyone else who
/// changes its credentials; `false`, with nothing changed, when something else is kept by now.
pub fn change(
    store: &dyn SecretStore,
    server: &str,
    before: Option<&Credentials>,
    after: Option<&Credentials>,
) -> Result<bool, SecretError> {
    let account = format!("{ACCOUNT}{server}");
    let _turn = store.turn(&account);
    let now = store.get(&account)?.and_then(|text| serde_json::from_str(&text).ok());
    if now.as_ref() != before {
        return Ok(false);
    }
    match after {
        Some(after) => keep(store, server, after)?,
        None => store.delete(&account)?,
    }
    Ok(true)
}

/// The credentials for `server` in `store`, as a connection that may move them to a new key pair takes them.
pub struct Kept<'a> {
    store: &'a dyn SecretStore,
    server: &'a str,
    /// Those the last attempt went with.
    used: RefCell<Option<Credentials>>,
}

impl<'a> Kept<'a> {
    pub fn new(store: &'a dyn SecretStore, server: &'a str) -> Kept<'a> {
        Kept {
            store,
            server,
            used: RefCell::new(None),
        }
    }

    /// Forgets the credentials the server refused, unless others took their place meanwhile.
    pub fn forget_refused(&self) -> Result<(), SecretError> {
        match &*self.used.borrow() {
            Some(used) => change(self.store, self.server, Some(used), None).map(drop),
            None => Ok(()),
        }
    }
}

impl Keyring for Kept<'_> {
    fn read(&self) -> Option<Credentials> {
        let kept = kept(self.store, self.server);
        self.used.replace(kept.clone());
        kept
    }

    fn replace(&self, before: &Credentials, after: &Credentials) -> io::Result<bool> {
        let replaced = change(self.store, self.server, Some(before), Some(after)).map_err(io::Error::other)?;
        if replaced {
            self.used.replace(Some(after.clone()));
        }
        Ok(replaced)
    }
}

/// A server followed by [`follow`]; dropping it stops the following after the current attempt.
pub struct Follow {
    stop: Arc<AtomicBool>,
}

impl Drop for Follow {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

/// Keeps a server reached, as the app's link to its own server does: `heard` gets the client and its route whenever
/// one connected, and `None` when it went away, after which `reach` runs again, at once and then less and less often.
pub fn follow(
    reach: impl Fn() -> Reached + Send + 'static,
    heard: impl Fn(Option<(Arc<Client>, Route)>) + Send + 'static,
) -> io::Result<Follow> {
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = Arc::clone(&stop);
    std::thread::Builder::new()
        .name("server-follow".into())
        .spawn(move || {
            let mut wait = CHECK;
            while !stopped.load(Ordering::Acquire) {
                match reach() {
                    Reached::Connected { client, route, .. } => {
                        let client = Arc::new(client);
                        heard(Some((Arc::clone(&client), route)));
                        while client.is_open() && !stopped.load(Ordering::Acquire) {
                            std::thread::sleep(CHECK);
                        }
                        heard(None);
                        wait = CHECK;
                    }
                    Reached::OtherVersion(_) | Reached::Unreachable(_) => {
                        std::thread::sleep(wait);
                        wait = (wait * 2).min(MOST_PATIENT);
                    }
                }
            }
        })?;
    Ok(Follow { stop })
}
