use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use ide_server_common::seats::Seats;
use rustix::event::{PollFd, PollFlags, poll};

use crate::Host;

struct Bound {
    /// The address and port asked for; port 0 binds a free one, as tests do.
    wanted: (IpAddr, u16),
    actual: SocketAddr,
    stop: Arc<AtomicBool>,
}

/// The addresses the listener is bound to.
#[derive(Default)]
pub(super) struct Listeners {
    bound: Vec<Bound>,
}

impl Listeners {
    /// Binds every address of `want` that is not bound yet and lets go of the rest; `start` runs each new listener.
    pub(super) fn reconcile(&mut self, want: Option<(Vec<IpAddr>, u16)>, start: impl Fn(TcpListener, Arc<AtomicBool>)) {
        let wanted: Vec<(IpAddr, u16)> = want
            .map(|(addresses, port)| addresses.into_iter().map(|address| (address, port)).collect())
            .unwrap_or_default();
        let (keep, drop): (Vec<Bound>, Vec<Bound>) = std::mem::take(&mut self.bound)
            .into_iter()
            .partition(|bound| wanted.contains(&bound.wanted));
        for bound in drop {
            stop(&bound);
        }
        self.bound = keep;
        for address in wanted {
            if self.bound.iter().any(|bound| bound.wanted == address) {
                continue;
            }
            match bind(address) {
                Ok(listener) => {
                    let Ok(actual) = listener.local_addr() else { continue };
                    let stop = Arc::new(AtomicBool::new(false));
                    start(listener, Arc::clone(&stop));
                    self.bound.push(Bound {
                        wanted: address,
                        actual,
                        stop,
                    });
                }
                Err(error) => {
                    let (ip, port) = address;
                    ide_core::diag::report("server", format!("cannot listen at {ip} port {port}: {error}"));
                }
            }
        }
    }

    /// Each bound address as `address:port`.
    pub(super) fn addresses(&self) -> Vec<String> {
        self.bound.iter().map(|bound| bound.actual.to_string()).collect()
    }
}

fn bind((ip, port): (IpAddr, u16)) -> std::io::Result<TcpListener> {
    TcpListener::bind(SocketAddr::new(ip, port))
}

/// Ends the accepting thread of `bound`, which a connection of its own wakes.
fn stop(bound: &Bound) {
    bound.stop.store(true, Ordering::Release);
    let _ = TcpStream::connect_timeout(&bound.actual, Duration::from_millis(500));
}

/// How many connections one listener serves at once, from the opening to the end of the conversation: a Mac holds one
/// for its link and one for each terminal it shows, an iPhone one, so only a flood comes near it.
pub(super) const CONNECTIONS: usize = 256;

/// Takes connections at `listener` until `stop`, each opened on a thread of its own while `seats` has room; one over
/// that is closed before its TLS handshake, and its device dials again later.
pub(super) fn accept_loop(listener: TcpListener, stop: Arc<AtomicBool>, hub: Weak<dyn Host>, seats: Seats) {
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

/// Whether the other end of `stream` is gone.
pub(super) fn has_ended(stream: &UnixStream) -> bool {
    let mut fds = [PollFd::new(stream, PollFlags::IN)];
    if poll(&mut fds, Some(&rustix::event::Timespec::default())).is_err() {
        return true;
    }
    let [fd] = &fds;
    fd.revents().intersects(PollFlags::HUP | PollFlags::ERR)
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use ide_server_common::origin::Origin;
    use ide_server_common::seats::Seat;

    use super::*;
    use crate::Network;

    /// A hub that has its network and takes no conversation.
    struct Hub(Network);

    impl Host for Hub {
        fn network(&self) -> &Network {
            &self.0
        }

        fn broadcast(&self, _: &ide_wire::Event) {}

        fn accept(self: Arc<Self>, _: UnixStream, _: Origin, _: Seat) -> std::io::Result<()> {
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
