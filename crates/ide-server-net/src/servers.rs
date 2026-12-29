//! Other servers at the network's door and this one at theirs (docs/phase-44.md, E634): both ways go over the tailnet
//! alone, and disconnecting ends both at once.

use std::io;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use ide_core::LockRepairing;
use ide_peering::wire::{Invitation, ServerGrant};
use ide_server_client::remote::DIAL;
use ide_server_common::seats::Seat;
use ide_wire::Listen;
use ide_wire_net::PublicKey;
use ide_wire_net::admit::ServerDoor;
use ide_wire_net::dial::Keyring;

use crate::directory::Directory;
use crate::{Host, Network, devices, grant};

/// How long the listener waits for a server that was invited.
pub const INVITED: Duration = Duration::from_secs(10 * 60);

/// Tells the conversations of servers from those of devices among the live ones.
const LIVE: &str = "server:";

fn live_name(server: &str) -> String {
    format!("{LIVE}{server}")
}

fn refused(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, why)
}

impl Network {
    /// The servers this one is connected with, read from the folder on first use.
    pub fn directory(&self) -> MutexGuard<'_, Directory> {
        self.directory
            .get_or_init(|| Mutex::new(Directory::load(self.dir())))
            .lock_repairing("the directory of servers", |directory| {
                *directory = Directory::load(self.dir());
            })
    }

    /// Where other servers reach this one, from now on for as long as an invitation lasts; empty where it listens in no
    /// tailnet.
    pub fn await_server(&self) -> Vec<String> {
        if self.book().settings().listen == Listen::Off {
            return Vec::new();
        }
        *self.awaited() = Some(Instant::now() + INVITED);
        self.reconcile();
        let listening = self.listening();
        let reached: Vec<SocketAddr> = (listening.iter())
            .filter_map(|address| address.parse::<SocketAddr>().ok())
            .filter(|address| self.takes(address.ip()))
            .collect();
        let ips: Vec<IpAddr> = reached
            .iter()
            .map(SocketAddr::ip)
            .filter(|ip| !ip.is_loopback())
            .collect();
        let name = (!ips.is_empty()).then(|| grant::tailnet_name(&ips)).flatten();
        let named = name
            .zip(reached.first())
            .map(|(name, first)| format!("{name}:{}", first.port()));
        named
            .into_iter()
            .chain(reached.iter().map(ToString::to_string))
            .collect()
    }

    fn awaited(&self) -> MutexGuard<'_, Option<Instant>> {
        self.awaited
            .lock_repairing("the wait for another server", |awaited| *awaited = None)
    }

    /// Whether the listener is wanted for another server.
    pub(crate) fn wants_servers(&self) -> bool {
        let awaited = *self.awaited();
        awaited.is_some_and(|until| Instant::now() < until) || !self.directory().is_empty()
    }

    /// Connects this server with the one of `invitation`, which may do what `allowed` says.
    pub fn link(&self, invitation: &Invitation, allowed: Vec<ServerGrant>) -> io::Result<()> {
        self.directory().link(invitation, allowed)?;
        self.hang_up_on(&invitation.server);
        self.reconcile();
        Ok(())
    }

    /// Forgets `server` and ends the connections both ways; whether it was connected.
    pub fn unlink(&self, server: &str) -> io::Result<bool> {
        let known = self.directory().unlink(server);
        self.hang_up_on(server);
        self.reconcile();
        known
    }

    fn hang_up_on(&self, server: &str) {
        let name = live_name(server);
        self.live().retain(|(of, stream)| {
            let its = *of == name;
            if its {
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
            !its
        });
    }

    /// Opens a conversation with `server` by the credentials `kept`, at the first of its addresses that answers. An
    /// address outside the tailnet is not dialled, whatever its name leads to.
    pub fn reach_server(&self, server: &str, kept: &dyn Keyring) -> io::Result<UnixStream> {
        let addresses = self.directory().get(server).map(|known| known.addresses.clone());
        let addresses = addresses.ok_or_else(|| refused("it was disconnected"))?;
        let mut last = io::Error::new(io::ErrorKind::NotFound, "it has no address in the tailnet");
        for address in addresses {
            let found = match address.to_socket_addrs() {
                Ok(found) => found,
                Err(error) => {
                    last = error;
                    continue;
                }
            };
            for found in found.filter(|found| self.takes(found.ip())) {
                match ide_wire_net::dial::open_server_kept(&found.to_string(), kept, devices::now(), DIAL) {
                    Ok(stream) => return self.hold(server, stream),
                    Err(error) if ide_wire_net::dial::refusal(&error).is_some() => return Err(error),
                    Err(error) => last = error,
                }
            }
        }
        Err(last)
    }

    /// Notes the conversation `stream` with `server`, unless it was disconnected meanwhile: the stream is listed first
    /// and the directory asked after that, so disconnecting finds either the one or the other.
    fn hold(&self, server: &str, stream: UnixStream) -> io::Result<UnixStream> {
        self.track(&live_name(server), &stream)?;
        let mut directory = self.directory();
        if directory.get(server).is_none() {
            drop(directory);
            let _ = stream.shutdown(std::net::Shutdown::Both);
            return Err(refused("it was disconnected meanwhile"));
        }
        directory.reached(server);
        Ok(stream)
    }

    pub(crate) fn let_server_in<H: Host + ?Sized>(
        &self,
        hub: &Arc<H>,
        server: &str,
        plain: UnixStream,
        seat: Seat,
    ) -> io::Result<()> {
        let plain = self.hold(server, plain)?;
        Arc::clone(hub).accept_server(server.to_owned(), plain, seat)
    }

    /// Notes the servers that are connected now, so none of them lapses.
    pub(crate) fn see_servers(&self) {
        for name in self.connected() {
            if let Some(server) = name.strip_prefix(LIVE) {
                self.directory().reached(server);
            }
        }
    }
}

impl ServerDoor for Network {
    /// A test's network has the loopback alone, which stands for the tailnet there.
    fn takes(&self, address: IpAddr) -> bool {
        if self.is_apart() {
            address.is_loopback()
        } else {
            ide_wire::is_tailnet(address)
        }
    }

    fn holder(&self, public: PublicKey) -> Option<String> {
        self.directory().holder(public)
    }

    fn enrolled(&self, server: &str, next: PublicKey) {
        if let Err(error) = self.directory().enroll(server, next) {
            ide_core::diag::report("server", format!("cannot keep the next key of a server: {error}"));
        }
    }

    fn admitted(&self, server: &str, key: PublicKey) {
        self.directory().admitted(server, key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_come_from_the_tailnet_and_from_nowhere_else() {
        let network = Network::new();
        for inside in ["100.64.0.1", "100.127.255.254", "fd7a:115c:a1e0::1"] {
            assert!(network.takes(inside.parse().unwrap()), "{inside}");
        }
        for outside in [
            "127.0.0.1",
            "::1",
            "192.168.1.2",
            "10.0.0.1",
            "100.63.0.1",
            "8.8.8.8",
            "fd00::1",
        ] {
            assert!(!network.takes(outside.parse().unwrap()), "{outside}");
        }
    }
}
