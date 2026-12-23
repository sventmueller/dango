//! The output waiting for the views of the server's terminals (E312, E325): each view's queue is bounded by chunks and
//! by bytes, and all views together by bytes, a chunk counted once however many views of its terminal wait for it. A
//! view that falls too far behind is let go at once, its waiting output dropped and its connection shut, rather than
//! slowing the program; its client attaches again and gets the history.

use std::collections::{HashMap, VecDeque};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};

use ide_core::LockRepairing;

/// Chunks of output waiting for one view.
pub(super) const VIEW_CHUNKS: usize = 4096;
/// Bytes waiting for one view, the history it gets when it attaches included; one larger chunk is still taken while
/// nothing else waits.
pub(super) const VIEW_BYTES: usize = 16 << 20;
/// Bytes waiting for all views of all terminals; past it the views furthest behind are let go.
pub(super) const ALL_BYTES: usize = 64 << 20;

pub(super) type Chunk = Arc<[u8]>;

fn key(chunk: &Chunk) -> usize {
    Arc::as_ptr(chunk).cast::<u8>().addr()
}

#[derive(Default)]
struct Ledger {
    /// Each waiting chunk by its address: the views it waits for, and its length.
    chunks: HashMap<usize, (usize, usize)>,
    bytes: usize,
    views: Vec<Weak<View>>,
}

impl Ledger {
    fn repair(&mut self) {
        self.bytes = self.chunks.values().map(|&(_, length)| length).sum();
    }
}

/// The bytes waiting for all views, shared by the server's terminals.
#[derive(Default)]
pub(super) struct Account {
    ledger: Mutex<Ledger>,
}

impl Account {
    fn lock(&self) -> MutexGuard<'_, Ledger> {
        self.ledger.lock_repairing("terminal output ledger", Ledger::repair)
    }

    fn add(&self, chunk: &Chunk) {
        let mut guard = self.lock();
        let ledger = &mut *guard;
        let entry = ledger.chunks.entry(key(chunk)).or_insert((0, chunk.len()));
        entry.0 += 1;
        if entry.0 == 1 {
            ledger.bytes += chunk.len();
        }
    }

    fn remove(&self, chunk: &Chunk) {
        let mut guard = self.lock();
        let ledger = &mut *guard;
        let key = key(chunk);
        let Some(entry) = ledger.chunks.get_mut(&key) else {
            return;
        };
        entry.0 -= 1;
        if entry.0 == 0 {
            let length = entry.1;
            ledger.chunks.remove(&key);
            ledger.bytes -= length;
        }
    }

    /// The bytes waiting for all views, each chunk once.
    pub(super) fn bytes(&self) -> usize {
        self.lock().bytes
    }

    /// Lets go of the views furthest behind while the views together hold more than [`ALL_BYTES`].
    pub(super) fn relieve(&self) {
        if self.bytes() <= ALL_BYTES {
            return;
        }
        let views: Vec<Arc<View>> = {
            let mut ledger = self.lock();
            ledger.views.retain(|view| view.strong_count() > 0);
            ledger.views.iter().filter_map(Weak::upgrade).collect()
        };
        while self.bytes() > ALL_BYTES {
            let Some(furthest) = views
                .iter()
                .filter(|view| view.waiting() > 0)
                .max_by_key(|view| view.waiting())
            else {
                return;
            };
            furthest.let_go();
        }
    }
}

#[derive(Default)]
struct Waiting {
    chunks: VecDeque<Chunk>,
    bytes: usize,
    /// No more output is taken; what waits still goes out unless the view was let go.
    closed: bool,
}

impl Waiting {
    fn repair(&mut self) {
        self.bytes = self.chunks.iter().map(|chunk| chunk.len()).sum();
    }
}

/// The output waiting for one view's connection.
pub(super) struct View {
    account: Arc<Account>,
    waiting: Mutex<Waiting>,
    ready: Condvar,
    /// The view's connection, shut when the view is let go so a write blocked on a slow client returns.
    stream: UnixStream,
    /// Whether its client reads the frames of `ide_wire::frames` rather than plain bytes.
    framed: bool,
}

impl View {
    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock_repairing("terminal view output", Waiting::repair)
    }

    pub(super) fn new(account: &Arc<Account>, stream: UnixStream, framed: bool) -> Arc<View> {
        let view = Arc::new(View {
            account: Arc::clone(account),
            waiting: Mutex::new(Waiting::default()),
            ready: Condvar::new(),
            stream,
            framed,
        });
        let mut ledger = account.lock();
        ledger.views.retain(|view| view.strong_count() > 0);
        ledger.views.push(Arc::downgrade(&view));
        view
    }

    pub(super) fn is_framed(&self) -> bool {
        self.framed
    }

    /// Queues `chunk`; false when the view is closed or, too far behind now, let go.
    pub(super) fn offer(&self, chunk: &Chunk) -> bool {
        let mut waiting = self.lock();
        if waiting.closed {
            return false;
        }
        let over = waiting.chunks.len() >= VIEW_CHUNKS
            || (waiting.bytes > 0 && waiting.bytes.saturating_add(chunk.len()) > VIEW_BYTES);
        if over {
            drop(waiting);
            self.let_go();
            return false;
        }
        waiting.chunks.push_back(Arc::clone(chunk));
        waiting.bytes += chunk.len();
        self.account.add(chunk);
        drop(waiting);
        self.ready.notify_one();
        true
    }

    /// The oldest waiting chunk, once there is one; `None` once the view is closed and nothing waits.
    pub(super) fn next(&self) -> Option<Chunk> {
        let mut waiting = self.lock();
        loop {
            if let Some(chunk) = waiting.chunks.pop_front() {
                waiting.bytes -= chunk.len();
                self.account.remove(&chunk);
                return Some(chunk);
            }
            if waiting.closed {
                return None;
            }
            waiting = match self.ready.wait(waiting) {
                Ok(waiting) => waiting,
                Err(poisoned) => {
                    drop(poisoned.into_inner());
                    self.lock()
                }
            };
        }
    }

    /// Takes no more output; what waits still goes out, then the connection ends.
    pub(super) fn finish(&self) {
        self.lock().closed = true;
        self.ready.notify_all();
    }

    /// Drops what waits and ends the connection at once.
    pub(super) fn let_go(&self) {
        let dropped = {
            let mut waiting = self.lock();
            waiting.closed = true;
            waiting.bytes = 0;
            std::mem::take(&mut waiting.chunks)
        };
        for chunk in &dropped {
            self.account.remove(chunk);
        }
        self.ready.notify_all();
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }

    /// The bytes waiting for this view.
    pub(super) fn waiting(&self) -> usize {
        self.lock().bytes
    }
}

#[cfg(test)]
mod tests;
