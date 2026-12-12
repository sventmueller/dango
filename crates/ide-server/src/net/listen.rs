use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use rustix::event::{PollFd, PollFlags, poll};

use crate::hub::Hub;

/// One bound address.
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

/// Takes connections at `listener` until `stop`, each opened on a thread of its own.
pub(super) fn accept_loop(listener: TcpListener, stop: Arc<AtomicBool>, hub: Weak<Hub>) {
    let spawned = std::thread::Builder::new()
        .name("server-net-accept".into())
        .spawn(move || {
            for stream in listener.incoming() {
                if stop.load(Ordering::Acquire) {
                    return;
                }
                let Ok(stream) = stream else { continue };
                let Some(hub) = hub.upgrade() else { return };
                let opened = std::thread::Builder::new()
                    .name("server-net-open".into())
                    .spawn(move || hub.network().open(&hub, stream));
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
