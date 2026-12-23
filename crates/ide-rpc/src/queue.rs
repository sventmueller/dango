//! The writer's queue (E312, E325): messages wait bounded by count and by the payload bytes they hold, frames by their
//! length and messages the writer builds itself by what their caller says they hold; data several of them share by one
//! key counts once. Cancelling and answering keep room of their own, so they get through to a peer that reads slowly.
//! What is urgent overtakes what waits, but never its own line nor a message overtaken often enough (E470).

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use ide_core::LockRepairing;
use ide_process::framing;

use crate::message::{RequestId, SendError};
use crate::pieces;

/// Messages that may wait for the writer outside the reserved room; more means the other side stopped reading.
pub(crate) const FRAMES: usize = 4096;
/// The payload bytes the waiting messages may hold; one larger message is still taken into an empty queue.
pub(crate) const BYTES: usize = 64 << 20;
/// The places beyond [`FRAMES`] that only cancelling and answering take.
pub(crate) const RESERVED: usize = 32;
/// The bytes cancelling and answering may hold beyond [`BYTES`]; one larger answer is still taken while no other waits,
/// and leaves the room of the small ones and of the ordinary messages as it is.
pub(crate) const RESERVED_BYTES: usize = 1 << 20;
/// How many urgent messages may overtake one that waits, or pass between two of its pieces, so that they never hold it
/// up for good.
pub(crate) const OVERTAKEN: usize = 64;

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

/// Where a message stands among those that wait for the writer: at the end, unless it is urgent.
///
/// An urgent message overtakes those that wait, but none of its own line; one that leaves in pieces it overtakes between
/// two of them. Messages that are not urgent keep the order they were sent in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Place {
    reserved: bool,
    urgent: bool,
    line: Option<u64>,
}

impl Place {
    /// At the end, within the room for ordinary messages.
    pub const fn ordinary() -> Place {
        Place {
            reserved: false,
            urgent: false,
            line: None,
        }
    }

    /// At the end, within the room kept for cancelling a call and answering one of the other side.
    pub const fn control() -> Place {
        Place {
            reserved: true,
            urgent: false,
            line: None,
        }
    }

    /// The place before every waiting message that is neither urgent nor of the same line.
    pub const fn urgent(self) -> Place {
        Place { urgent: true, ..self }
    }

    /// The place behind every waiting message of `line`, such as those about one session.
    pub const fn in_line(self, line: u64) -> Place {
        Place {
            line: Some(line),
            ..self
        }
    }
}

pub(crate) enum Out {
    Frame(Vec<u8>),
    Built(Build),
}

/// How much of a message left in pieces.
#[derive(Clone, Copy)]
struct Cut {
    /// The number its pieces carry.
    message: u64,
    /// Where its body starts in its frame.
    start: usize,
    /// Where its next piece starts.
    at: usize,
}

struct Item {
    out: Out,
    /// Set once its first piece left.
    cut: Option<Cut>,
    /// The call the message is, which it can be withdrawn by.
    call: Option<RequestId>,
    place: Place,
    /// How many messages overtook it.
    overtaken: usize,
    held: Held,
    /// What the item added to the reserved bytes.
    reserved: usize,
    /// What the item added to the bytes of large answers.
    large: usize,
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
    /// The part of `bytes` that answers larger than [`RESERVED_BYTES`] hold.
    large: usize,
    shared: HashMap<usize, Shared>,
    ending: bool,
    /// The largest piece a message leaves in, `None` while the other side takes only whole ones.
    piece: Option<usize>,
    /// How many messages left in pieces.
    cuts: u64,
}

impl State {
    /// What `held` adds to the bytes held.
    fn adds(&self, held: Held) -> usize {
        match held.key.and_then(|key| self.shared.get(&key)) {
            Some(shared) => held.bytes.saturating_sub(shared.bytes),
            None => held.bytes,
        }
    }

    fn admits(&self, place: Place, adds: usize) -> bool {
        let fits = self.bytes.saturating_add(adds) <= BYTES;
        if place.reserved {
            let room = if adds > RESERVED_BYTES {
                self.large == 0
            } else {
                self.reserved_bytes.saturating_add(adds) <= RESERVED_BYTES
            };
            self.items.len() < FRAMES + RESERVED && (room || fits)
        } else {
            let ordinary = self.bytes.saturating_sub(self.large);
            self.items.len() < FRAMES && (ordinary == 0 || ordinary.saturating_add(adds) <= BYTES)
        }
    }

    /// Puts `item` at its place among those that wait.
    fn line_up(&mut self, item: Item) {
        if !item.place.urgent {
            self.items.push_back(item);
            return;
        }
        let holds = |waiting: &Item| {
            waiting.overtaken >= OVERTAKEN || (waiting.place.line.is_some() && waiting.place.line == item.place.line)
        };
        let behind = self.items.iter().rposition(holds).map_or(0, |at| at + 1);
        let urgent = (self.items.iter().skip(behind))
            .take_while(|waiting| waiting.place.urgent)
            .count();
        let at = behind + urgent;
        for waiting in self.items.iter_mut().skip(at) {
            waiting.overtaken += 1;
        }
        self.items.insert(at, item);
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
        self.large -= item.large;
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

    /// The first message, or the next piece of it; one that leaves in pieces stays first until its last.
    fn take_next(&mut self) -> Option<Taken> {
        if let Some(piece) = self.take_piece() {
            return Some(piece);
        }
        let item = self.items.pop_front()?;
        self.let_go(&item);
        Some(Taken {
            out: item.out,
            call: item.call,
        })
    }

    fn take_piece(&mut self) -> Option<Taken> {
        let size = self.piece?;
        let item = self.items.front_mut()?;
        let Out::Frame(frame) = &item.out else {
            return None;
        };
        let cut = match item.cut {
            Some(cut) => cut,
            None => {
                let start = framing::body_start(frame).filter(|start| frame.len() - start > size)?;
                self.cuts += 1;
                Cut {
                    message: self.cuts,
                    start,
                    at: start,
                }
            }
        };
        let end = cut.at.saturating_add(size).min(frame.len());
        let out = Out::Frame(pieces::piece(
            cut.message,
            frame.len() - cut.start,
            frame.get(cut.at..end)?,
        ));
        if end < frame.len() {
            item.cut = Some(Cut { at: end, ..cut });
            item.overtaken = 0;
            return Some(Taken { out, call: None });
        }
        let item = self.items.pop_front()?;
        self.let_go(&item);
        Some(Taken { out, call: item.call })
    }

    /// Takes the message at `at` back; of one whose first pieces left, the word that the rest does not come stays.
    fn take_back(&mut self, at: usize) {
        let Some(mut item) = self.items.remove(at) else {
            return;
        };
        self.let_go(&item);
        if let Some(cut) = item.cut.take() {
            item.out = Out::Frame(pieces::piece(cut.message, 0, &[]));
            (item.call, item.held) = (None, Held::own(0));
            (item.reserved, item.large) = (0, 0);
            self.items.insert(at, item);
        }
    }

    /// Counts the bytes, the reserved bytes and the shared data again from the waiting items.
    fn repair(&mut self) {
        self.bytes = 0;
        self.reserved_bytes = 0;
        self.large = 0;
        self.shared.clear();
        for item in &self.items {
            self.reserved_bytes += item.reserved;
            self.large += item.large;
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

/// A message or a piece of one the writer took, and the call it is or ends.
pub(crate) struct Taken {
    pub(crate) out: Out,
    pub(crate) call: Option<RequestId>,
}

/// The messages that wait for the writer, in the order it writes them.
#[derive(Default)]
pub(crate) struct Queue {
    state: Mutex<State>,
    ready: Condvar,
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock_repairing("message queue", State::repair)
    }

    /// Takes `out`, which is the call `call`, at its `place`, or says why not.
    pub(crate) fn push(&self, out: Out, held: Held, place: Place, call: Option<RequestId>) -> Result<(), SendError> {
        let mut state = self.lock();
        if state.ending {
            return Err(SendError::Closed);
        }
        let adds = state.adds(held);
        if !state.admits(place, adds) {
            return Err(SendError::Congested);
        }
        state.take_in(held, adds);
        let (reserved, large) = match place.reserved {
            true if adds > RESERVED_BYTES => (0, adds),
            true => (adds, 0),
            false => (0, 0),
        };
        state.reserved_bytes += reserved;
        state.large += large;
        state.line_up(Item {
            out,
            cut: None,
            call,
            place,
            overtaken: 0,
            held,
            reserved,
            large,
        });
        drop(state);
        self.ready.notify_one();
        Ok(())
    }

    /// Takes the message of `call` back; `false` when it does not wait any more.
    pub(crate) fn withdraw(&self, call: RequestId) -> bool {
        let mut state = self.lock();
        let at = state.items.iter().position(|item| item.call == Some(call));
        if let Some(at) = at {
            state.take_back(at);
        }
        at.is_some()
    }

    /// Lets every message with a body above `size` leave in pieces from now on.
    pub(crate) fn cut_at(&self, size: usize) {
        self.lock().piece = Some(size);
    }

    /// Whether messages leave in pieces.
    pub(crate) fn is_cutting(&self) -> bool {
        self.lock().piece.is_some()
    }

    /// The first message, or the next piece of it, once there is one; `None` once the queue ended and nothing waits.
    pub(crate) fn pop(&self) -> Option<Taken> {
        let mut state = self.lock();
        loop {
            if let Some(taken) = state.take_next() {
                return Some(taken);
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
