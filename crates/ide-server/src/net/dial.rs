//! The client's side of a remote server: the direct network connection first, the ssh bridge next, and otherwise
//! "not reachable", after which the caller falls back to iCloud.

use std::io;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ide_secrets::{SecretError, SecretStore};
use ide_wire::{Call, ClientKind, Reply};
use ide_wire_net::{Credentials, Fingerprint, Key};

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
    },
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
        let plain = ide_wire_net::dial::open(address, credentials, DIAL)?;
        Client::over(plain, kind, version)
    }
}

/// Pairs with the server at `address` with the `code` it shows, as the device called `name`.
pub fn pair(address: &str, code: &str, name: &str) -> io::Result<Credentials> {
    ide_wire_net::dial::pair(address, code, name, DIAL)
}

/// Pairs the caller itself through `client`, a connection the server trusts already, such as the ssh bridge, so
/// later connections can go over the network without a code; the credentials and the port the server listens at.
pub fn paired_over(client: &Client, name: &str) -> io::Result<(Credentials, u16)> {
    let reply = client
        .call(Call::PairDevice { name: name.to_string() }, ASK)
        .map_err(|error| io::Error::new(io::ErrorKind::PermissionDenied, error))?;
    let Reply::Paired(paired) = reply else {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "no credentials"));
    };
    let credentials = Credentials {
        device: paired.device,
        key: Key::from_hex(&paired.key).ok_or_else(|| io::Error::other("a malformed key"))?,
        fingerprint: Fingerprint::from_hex(&paired.fingerprint).ok_or_else(|| io::Error::other("a malformed pin"))?,
    };
    Ok((credentials, paired.port))
}

/// Reaches a server in the order the owner set: each of `addresses` directly with `credentials`, then `bridge`,
/// which opens the ssh bridge and yields the end of its socket pair.
pub fn reach(
    addresses: &[String],
    credentials: Option<&Credentials>,
    bridge: Option<&dyn Fn() -> io::Result<UnixStream>>,
    kind: ClientKind,
    version: &str,
) -> Reached {
    let mut why = String::from("the server is paired with no way to reach it");
    if let Some(credentials) = credentials {
        for address in addresses {
            match Client::remote(address, credentials, kind, version) {
                Ok(client) => {
                    return Reached::Connected {
                        client,
                        route: Route::Direct(address.clone()),
                    };
                }
                Err(error) => why = format!("{address}: {error}"),
            }
        }
    }
    if let Some(bridge) = bridge {
        match bridge()
            .map_err(ConnectError::Unreachable)
            .and_then(|stream| Client::over(stream, kind, version))
        {
            Ok(client) => {
                return Reached::Connected {
                    client,
                    route: Route::Bridge,
                };
            }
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
                    Reached::Connected { client, route } => {
                        let client = Arc::new(client);
                        heard(Some((Arc::clone(&client), route)));
                        while client.is_open() && !stopped.load(Ordering::Acquire) {
                            std::thread::sleep(CHECK);
                        }
                        heard(None);
                        wait = CHECK;
                    }
                    Reached::Unreachable(_) => {
                        std::thread::sleep(wait);
                        wait = (wait * 2).min(MOST_PATIENT);
                    }
                }
            }
        })?;
    Ok(Follow { stop })
}
