//! The writer's queue (E312, E325): messages wait bounded by count and by the payload bytes they hold, frames by their
//! length and messages the writer builds itself by what their caller says they hold; data several of them share by one
//! key counts once. Cancelling and answering keep room of their own, so they get through to a peer that reads slowly.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use ide_core::LockRepairing;

use crate::SendError;

/// Messages that may wait for the writer outside the reserved room; more means the other side stopped reading.
pub(crate) const FRAMES: usize = 4096;
/// The payload bytes the waiting messages may hold; one larger message is still taken into an empty queue.
pub(crate) const BYTES: usize = 64 << 20;
/// The places beyond [`FRAMES`] that only cancelling and answering take.
pub(crate) const RESERVED: usize = 32;
/// The bytes cancelling and answering may hold beyond [`BYTES`]; one larger answer is still taken while no other waits.
pub(crate) const RESERVED_BYTES: usize = 1 << 20;

/// A frame the writer builds itself, in its turn; `None` writes nothing.
pub(crate) type Build = Box<dyn FnOnce() -> Option<Vec<u8>> + Send>;

/// What a queued message holds until the writer takes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Held {
    bytes: usize,
    key: Option<usize>,
}

impl Held {
    /// `bytes` the message alone holds.
    pub const fn own(bytes: usize) -> Held {
        Held { bytes, key: None }
    }

    /// `bytes` of data other waiting messages may hold too, told apart by `key`; counted once, at the largest size a
    /// waiting message gave for it.
    pub const fn shared(key: usize, bytes: usize) -> Held {
        Held { bytes, key: Some(key) }
    }

    /// `bytes` of the data behind `data`, counted once however many waiting messages hold it.
    pub fn of_arc<T: ?Sized>(data: &Arc<T>, bytes: usize) -> Held {
        Held::shared(Arc::as_ptr(data).cast::<()>().addr(), bytes)
    }
}

/// Which room a message waits in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Room {
    Regular,
    /// Cancelling a call or answering one of the other side.
    Reserved,
}

pub(crate) enum Out {
    Frame(Vec<u8>),
    Built(Build),
}

struct Item {
    out: Out,
    held: Held,
    /// What the item added to the reserved bytes.
    reserved: usize,
}

struct Shared {
    refs: usize,
    bytes: usize,
}

#[derive(Default)]
struct State {
    items: VecDeque<Item>,
    bytes: usize,
    reserved_bytes: usize,
    shared: HashMap<usize, Shared>,
    ending: bool,
}

impl State {
    /// What `held` adds to the bytes held.
    fn adds(&self, held: Held) -> usize {
        match held.key.and_then(|key| self.shared.get(&key)) {
            Some(shared) => held.bytes.saturating_sub(shared.bytes),
            None => held.bytes,
        }
    }

    fn admits(&self, room: Room, adds: usize) -> bool {
        match room {
            Room::Regular => self.items.len() < FRAMES && (self.bytes == 0 || self.bytes.saturating_add(adds) <= BYTES),
            Room::Reserved => {
                self.items.len() < FRAMES + RESERVED
                    && (self.reserved_bytes == 0
                        || self.reserved_bytes.saturating_add(adds) <= RESERVED_BYTES
                        || self.bytes.saturating_add(adds) <= BYTES)
            }
        }
    }

    fn take_in(&mut self, held: Held, adds: usize) {
        self.bytes += adds;
        if let Some(key) = held.key {
            let shared = self.shared.entry(key).or_insert(Shared { refs: 0, bytes: 0 });
            shared.refs += 1;
            shared.bytes = shared.bytes.max(held.bytes);
        }
    }

    fn let_go(&mut self, item: &Item) {
        self.reserved_bytes -= item.reserved;
        let freed = match item.held.key {
            None => item.held.bytes,
            Some(key) => match self.shared.get_mut(&key) {
                Some(shared) if shared.refs > 1 => {
                    shared.refs -= 1;
                    0
                }
                _ => self.shared.remove(&key).map_or(0, |shared| shared.bytes),
            },
        };
        self.bytes -= freed;
    }

    /// Counts the bytes, the reserved bytes and the shared data again from the waiting items.
    fn repair(&mut self) {
        self.bytes = 0;
        self.reserved_bytes = 0;
        self.shared.clear();
        for item in &self.items {
            self.reserved_bytes += item.reserved;
            match item.held.key {
                None => self.bytes += item.held.bytes,
                Some(key) => {
                    let shared = self.shared.entry(key).or_insert(Shared { refs: 0, bytes: 0 });
                    shared.refs += 1;
                    shared.bytes = shared.bytes.max(item.held.bytes);
                }
            }
        }
        self.bytes += self.shared.values().map(|shared| shared.bytes).sum::<usize>();
    }
}

/// The messages that wait for the writer, in the order they were taken.
#[derive(Default)]
pub(crate) struct Queue {
    state: Mutex<State>,
    ready: Condvar,
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock_repairing("message queue", State::repair)
    }

    /// Takes `out` at the end in `room`, or says why not.
    pub(crate) fn push(&self, out: Out, held: Held, room: Room) -> Result<(), SendError> {
        let mut state = self.lock();
        if state.ending {
            return Err(SendError::Closed);
        }
        let adds = state.adds(held);
        if !state.admits(room, adds) {
            return Err(SendError::Congested);
        }
        state.take_in(held, adds);
        let reserved = match room {
            Room::Regular => 0,
            Room::Reserved => adds,
        };
        state.reserved_bytes += reserved;
        state.items.push_back(Item { out, held, reserved });
        drop(state);
        self.ready.notify_one();
        Ok(())
    }

    /// The oldest message, once there is one; `None` once the queue ended and nothing waits.
    pub(crate) fn pop(&self) -> Option<Out> {
        let mut state = self.lock();
        loop {
            if let Some(item) = state.items.pop_front() {
                state.let_go(&item);
                return Some(item.out);
            }
            if state.ending {
                return None;
            }
            state = match self.ready.wait(state) {
                Ok(state) => state,
                Err(poisoned) => {
                    drop(poisoned.into_inner());
                    self.lock()
                }
            };
        }
    }

    /// Takes nothing more; what waits is still handed out.
    pub(crate) fn end(&self) {
        self.lock().ending = true;
        self.ready.notify_all();
    }

    /// Takes nothing more and lets go of what waits, for a writer that cannot write any more.
    pub(crate) fn abandon(&self) {
        let left = {
            let mut state = self.lock();
            state.ending = true;
            let left = std::mem::take(&mut state.items);
            for item in &left {
                state.let_go(item);
            }
            left
        };
        self.ready.notify_all();
        drop(left);
    }

    /// The messages that wait and the payload bytes they hold.
    pub(crate) fn load(&self) -> (usize, usize) {
        let state = self.lock();
        (state.items.len(), state.bytes)
    }
}

#[cfg(test)]
mod tests;
