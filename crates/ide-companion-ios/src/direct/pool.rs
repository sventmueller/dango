//! The connections to the paired servers while the app is in front: one per server, kept between calls and kept alive
//! by a call every [`PING`], so the server counts the iPhone as connected until the app leaves the front, and a thread
//! that reads every second does not dial every second.

use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use ide_wire_net::Fingerprint;

use super::{Connection, Server};

/// How often a kept connection calls at least; more often where a server allows less than three times that of silence.
const PING: Duration = Duration::from_secs(20);

/// The least time between two pings, whatever a server says.
const SHORTEST_PING: Duration = Duration::from_secs(1);

type Slot = Arc<Mutex<Option<Connection>>>;

struct Pool {
    /// The kept connection of each server, by its certificate's fingerprint; a call holds the slot's lock, so the calls
    /// to one server take turns.
    slots: Vec<(Fingerprint, Slot)>,
    /// The app is in front, so connections are kept.
    front: bool,
    pinging: bool,
}

static POOL: Mutex<Pool> = Mutex::new(Pool {
    slots: Vec::new(),
    front: true,
    pinging: false,
});

fn pool() -> MutexGuard<'static, Pool> {
    POOL.lock().unwrap_or_else(PoisonError::into_inner)
}

fn lock(slot: &Slot) -> MutexGuard<'_, Option<Connection>> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keeps connections while the app is `front`; leaving the front closes them, as iOS suspends the app with them.
pub(crate) fn set_front(front: bool) {
    let closed = {
        let mut pool = pool();
        pool.front = front;
        if front {
            Vec::new()
        } else {
            std::mem::take(&mut pool.slots)
        }
    };
    for (_, slot) in closed {
        if let Ok(mut kept) = slot.try_lock() {
            kept.take();
        }
    }
}

/// Runs `call` on the kept connection to `server`, opening one at `version` where none is. A kept connection the
/// server hung up on is opened again, as the call cannot have reached the server; after a timeout it is not, as the
/// server may have carried the call out.
pub(crate) fn with<T>(
    server: &Server,
    version: &str,
    call: impl FnMut(&mut Connection) -> io::Result<T>,
) -> io::Result<T> {
    with_opened(server, || Connection::open(server, version), call)
}

/// Runs `call` on a connection to `server` at `version` opened for it alone and closed after it.
pub(crate) fn alone<T>(
    server: &Server,
    version: &str,
    call: impl FnOnce(&mut Connection) -> io::Result<T>,
) -> io::Result<T> {
    call(&mut Connection::open(server, version)?)
}

/// `with`, opening a connection with `open` where none is kept.
fn with_opened<T>(
    server: &Server,
    open: impl FnOnce() -> io::Result<Connection>,
    mut call: impl FnMut(&mut Connection) -> io::Result<T>,
) -> io::Result<T> {
    let slot = slot(server.credentials.fingerprint);
    let mut kept = lock(&slot);
    if let Some(connection) = kept.as_mut() {
        let result = call(connection);
        match &result {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {}
            Err(error) => {
                kept.take();
                if !hung_up(error) {
                    return result;
                }
            }
        }
        if kept.is_some() {
            return result;
        }
    }
    let mut connection = open()?;
    let result = call(&mut connection);
    let usable = result
        .as_ref()
        .map_or_else(|error| error.kind() == io::ErrorKind::PermissionDenied, |_| true);
    if usable && keep() {
        *kept = Some(connection);
    }
    result
}

/// Whether the server closed the connection, rather than took too long or answered nonsense.
fn hung_up(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::UnexpectedEof
            | io::ErrorKind::BrokenPipe
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::NotConnected
    )
}

fn slot(fingerprint: Fingerprint) -> Slot {
    let mut pool = pool();
    if let Some((_, slot)) = pool.slots.iter().find(|(known, _)| *known == fingerprint) {
        return Arc::clone(slot);
    }
    let slot = Slot::default();
    pool.slots.push((fingerprint, Arc::clone(&slot)));
    slot
}

/// Whether a connection may be kept now, starting the pings where none run.
fn keep() -> bool {
    let mut pool = pool();
    if !pool.front {
        return false;
    }
    if !pool.pinging {
        let spawned = std::thread::Builder::new().name("companion-ping".into()).spawn(ping);
        match spawned {
            Ok(_) => pool.pinging = true,
            Err(error) => eprintln!("companion: cannot keep the servers' connections alive: {error}"),
        }
    }
    true
}

/// Calls every kept connection that is not in use every [`PING`] or as often as a server wants, and drops those that no
/// longer answer.
fn ping() {
    loop {
        std::thread::sleep(pause());
        if !ping_once() {
            return;
        }
    }
}

/// How long the pings may rest, by what the servers of the kept connections allow.
fn pause() -> Duration {
    let slots: Vec<Slot> = pool().slots.iter().map(|(_, slot)| Arc::clone(slot)).collect();
    let allowed = slots.iter().filter_map(|slot| {
        let kept = slot.try_lock().ok()?;
        Some(kept.as_ref()?.silence()? / 3)
    });
    allowed.fold(PING, Duration::min).max(SHORTEST_PING)
}

/// One round of [`ping`]; whether the pings go on.
fn ping_once() -> bool {
    let slots: Vec<Slot> = {
        let mut pool = pool();
        if !pool.front || pool.slots.is_empty() {
            pool.pinging = false;
            return false;
        }
        pool.slots.iter().map(|(_, slot)| Arc::clone(slot)).collect()
    };
    for slot in slots {
        let Ok(mut kept) = slot.try_lock() else { continue };
        if let Some(connection) = kept.as_mut()
            && connection.ping().is_err()
        {
            kept.take();
        }
    }
    true
}

#[cfg(test)]
mod tests;
