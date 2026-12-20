//! The streams, the writer queue, and the table of calls waiting for an answer, which the shared timer expires once
//! neither their own frame nor an answer moved for as long as they may wait (E469).

use std::collections::HashMap;
use std::io::{self, BufReader, Read, Write};
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use ide_core::{LockIgnoringPoison, LockRepairing};
use ide_process::framing;

use crate::flow::{Moving, Wait};
use crate::pieces::{self, Joined, Joiner, Limits};
use crate::queue::{Build, Held, Out, Place, Queue};

/// The number of a call or message of one transport, which its answer carries back; never reused while the transport
/// runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestId(i64);

impl RequestId {
    /// The id an answer named by `number` on the wire.
    pub const fn new(number: i64) -> RequestId {
        RequestId(number)
    }

    /// The number the id goes on the wire as.
    pub const fn get(self) -> i64 {
        self.0
    }
}

/// What waits for an answer; exactly one of its ends happens: the receiver [`take`](Transport::take)s it, it
/// expires, or the transport closes, which a failed write to the other side does too.
pub trait Call: Send + Sized + 'static {
    /// The transport closed before an answer came.
    fn closed(self);
    /// The deadline passed before an answer came; the call `id` is already off the table.
    fn expired(self, id: RequestId, transport: &Transport<Self>);
    /// The deadline passed while the frame of the call `id` still waited to be written; it was taken back, so the
    /// other side never hears of the call.
    fn unsent(self, id: RequestId, transport: &Transport<Self>) {
        self.expired(id, transport);
    }
}

/// Hears what the other side sends.
pub trait Receiver<C: Call>: Send + Sync + 'static {
    /// One frame's body, in the order the frames came.
    fn receive(&self, transport: &Arc<Transport<C>>, body: &[u8]);
    /// The stream ended or broke; every waiting call has been closed.
    fn ended(&self);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendError {
    /// The writer queue is full, by count or by bytes: the other side stopped reading or reads too slowly.
    Congested,
    /// The message is larger than the other side said it takes; nothing of it went out.
    TooLarge,
    Closed,
}

impl std::fmt::Display for SendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            SendError::Congested => "the other side stopped reading",
            SendError::TooLarge => "the message is larger than the other side takes",
            SendError::Closed => "the connection is closed",
        })
    }
}

impl std::error::Error for SendError {}

/// Which way a call waits for something to move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Its frame is not written yet.
    Out,
    /// Its answer is not there yet.
    In,
}

struct Waiting<C> {
    call: C,
    way: Way,
    wait: Wait,
}

struct Pending<C> {
    calls: HashMap<RequestId, Waiting<C>>,
    closed: bool,
}

pub struct Transport<C> {
    out: Arc<Queue>,
    incoming: Mutex<Moving>,
    outgoing: Mutex<Moving>,
    pending: Mutex<Pending<C>>,
    next: AtomicI64,
    /// The largest message the other side said it takes.
    largest: AtomicUsize,
    /// The transport itself, for the timers of its calls, which must not keep it alive.
    me: Weak<Transport<C>>,
}

impl<C: Call> Transport<C> {
    /// Starts reading `input` and writing `output`; `receiver` hears every frame. The threads are named like
    /// `lsp-read-gopls`, after `protocol` and `label`.
    pub fn start(
        input: impl Read + Send + 'static,
        output: impl Write + Send + 'static,
        receiver: Arc<dyn Receiver<C>>,
        protocol: &str,
        label: &str,
    ) -> io::Result<Arc<Transport<C>>> {
        Transport::run(input, output, receiver, (protocol, label), None)
    }

    /// [`start`](Transport::start) for another side that may send large messages in pieces, up to
    /// [`Limits::STANDARD`]; a piece beyond them ends the transport.
    pub fn start_joining(
        input: impl Read + Send + 'static,
        output: impl Write + Send + 'static,
        receiver: Arc<dyn Receiver<C>>,
        protocol: &str,
        label: &str,
    ) -> io::Result<Arc<Transport<C>>> {
        let joiner = Joiner::new(Limits::STANDARD);
        Transport::run(input, output, receiver, (protocol, label), Some(joiner))
    }

    fn run(
        input: impl Read + Send + 'static,
        output: impl Write + Send + 'static,
        receiver: Arc<dyn Receiver<C>>,
        (protocol, label): (&str, &str),
        joiner: Option<Joiner>,
    ) -> io::Result<Arc<Transport<C>>> {
        let out = Arc::new(Queue::default());
        let queue = Arc::clone(&out);
        let transport = Arc::new_cyclic(|me| Transport {
            out,
            incoming: Mutex::default(),
            outgoing: Mutex::default(),
            pending: Mutex::new(Pending {
                calls: HashMap::new(),
                closed: false,
            }),
            next: AtomicI64::new(1),
            largest: AtomicUsize::new(usize::MAX),
            me: me.clone(),
        });
        let writer_name = format!("{protocol}-write-{label}");
        let written = Written(Weak::clone(&transport.me));
        let started = std::thread::Builder::new().name(writer_name.clone()).spawn(move || {
            ide_core::priority::set_qos(ide_core::priority::Qos::UserInitiated);
            if write_all(output, &queue, &written, &writer_name).is_err()
                && let Some(transport) = written.0.upgrade()
            {
                transport.close();
            }
        });
        let reader = Arc::clone(&transport);
        let read_name = format!("{protocol}-read-{label}");
        let started = started.and_then(|_| {
            std::thread::Builder::new().name(read_name.clone()).spawn(move || {
                ide_core::priority::set_qos(ide_core::priority::Qos::UserInitiated);
                read_all(input, joiner, &reader, &*receiver, &read_name);
            })
        });
        if let Err(error) = started {
            transport.close();
            return Err(error);
        }
        Ok(transport)
    }

    /// A number no other call or message of this transport has had.
    pub fn next_id(&self) -> RequestId {
        RequestId(self.next.fetch_add(1, Ordering::Relaxed))
    }

    /// Queues `frame` and keeps `call` until its answer, the end of the transport, or until nothing moved for `timeout`:
    /// the time its frame is being written, waits behind frames that are, and the time an answer arrives in do not
    /// count. When this returns an error, `call` is dropped without any of its ends.
    pub fn call(&self, id: RequestId, frame: Vec<u8>, timeout: Duration, call: C) -> Result<(), SendError> {
        self.call_at(Place::ordinary(), id, frame, timeout, call)
    }

    /// Queues a call as [`call`](Transport::call) does, in the room kept for calls that end or cancel something, so
    /// it gets through while ordinary messages fill the queue.
    pub fn call_control(&self, id: RequestId, frame: Vec<u8>, timeout: Duration, call: C) -> Result<(), SendError> {
        self.call_at(Place::control(), id, frame, timeout, call)
    }

    /// Queues a call as [`call`](Transport::call) does, at `place` among those that wait.
    pub fn call_at(
        &self,
        place: Place,
        id: RequestId,
        frame: Vec<u8>,
        timeout: Duration,
        call: C,
    ) -> Result<(), SendError> {
        self.admit(frame.len())?;
        {
            let mut pending = self.lock();
            if pending.closed {
                return Err(SendError::Closed);
            }
            let wait = self.moving(Way::Out).wait(Instant::now(), timeout);
            pending.calls.insert(
                id,
                Waiting {
                    call,
                    way: Way::Out,
                    wait,
                },
            );
        }
        let held = Held::own(frame.len());
        if let Err(error) = self.out.push(Out::Frame(frame), held, place, Some(id))
            && self.lock().calls.remove(&id).is_some()
        {
            return Err(error);
        }
        self.look_after(id, timeout);
        Ok(())
    }

    /// Queues `frame` without waiting for anything.
    pub fn send(&self, frame: Vec<u8>) -> Result<(), SendError> {
        self.send_at(Place::ordinary(), frame)
    }

    /// Queues `frame` in the room kept for cancelling a call and answering one of the other side, so it gets through
    /// while ordinary messages fill the queue.
    pub fn send_control(&self, frame: Vec<u8>) -> Result<(), SendError> {
        self.send_at(Place::control(), frame)
    }

    /// Queues `frame` without waiting for anything, at `place` among those that wait.
    pub fn send_at(&self, place: Place, frame: Vec<u8>) -> Result<(), SendError> {
        self.admit(frame.len())?;
        let held = Held::own(frame.len());
        self.out.push(Out::Frame(frame), held, place, None)
    }

    /// Queues a frame that `build` makes on the writer thread, in order with every other frame: for a large one,
    /// such as a whole document, which the caller should not spend the time on. `held` is what `build` keeps until
    /// then, which the queue's bound on bytes counts.
    pub fn send_built(&self, held: Held, build: Build) -> Result<(), SendError> {
        self.out.push(Out::Built(build), held, Place::ordinary(), None)
    }

    /// Sends large messages in pieces from now on, as the other side said it joins them, none larger than `piece` bytes
    /// where it said so.
    pub fn send_in_pieces(&self, piece: Option<usize>) {
        self.out.cut_at(piece.unwrap_or(pieces::SIZE).clamp(1, pieces::SIZE));
    }

    /// Refuses messages above `largest` bytes with [`SendError::TooLarge`] from now on, as the other side said.
    pub fn limit(&self, largest: usize) {
        self.largest.store(largest, Ordering::Relaxed);
    }

    fn admit(&self, bytes: usize) -> Result<(), SendError> {
        match bytes <= self.largest.load(Ordering::Relaxed) {
            true => Ok(()),
            false => Err(SendError::TooLarge),
        }
    }

    /// Whether the other side takes a frame of `bytes` at all.
    pub fn carries(&self, bytes: usize) -> bool {
        let carried = match self.out.is_cutting() {
            true => Limits::STANDARD.total,
            false => framing::MAX_MESSAGE,
        };
        bytes <= carried.min(self.largest.load(Ordering::Relaxed))
    }

    /// The messages that wait for the writer and the payload bytes they hold, data they share counted once.
    pub fn waiting(&self) -> (usize, usize) {
        self.out.load()
    }

    /// The call `id` off the table, to answer or cancel it; `None` when it already ended.
    pub fn take(&self, id: RequestId) -> Option<C> {
        self.lock().calls.remove(&id).map(|waiting| waiting.call)
    }

    /// Closes the other side's input once everything queued is written.
    pub fn end_input(&self) {
        self.out.end();
    }

    /// Whether the transport still carries messages.
    pub fn is_open(&self) -> bool {
        !self.lock().closed
    }

    /// Closes every waiting call and ends the other side's input; nothing more can be called.
    pub fn close(&self) {
        let calls: Vec<C> = {
            let mut pending = self.lock();
            pending.closed = true;
            pending.calls.drain().map(|(_, waiting)| waiting.call).collect()
        };
        self.end_input();
        for call in calls {
            contained(|| call.closed());
        }
    }

    /// Looks at the call `id` on the timer thread once `delay` passed.
    fn look_after(&self, id: RequestId, delay: Duration) {
        let transport = Weak::clone(&self.me);
        ide_core::timer::after(delay, move || {
            if let Some(transport) = transport.upgrade()
                && let Some(left) = transport.look(id, Instant::now())
            {
                transport.look_after(id, left);
            }
        });
    }

    /// Expires the call `id` when nothing moved for it as long as it may wait at `now`, and otherwise says when to look
    /// again; `None` once it waits no more.
    fn look(&self, id: RequestId, now: Instant) -> Option<Duration> {
        let expired = {
            let mut pending = self.lock();
            let waiting = pending.calls.get(&id)?;
            if let Some(left) = self.moving(waiting.way).left(&waiting.wait, now) {
                return Some(left);
            }
            pending.calls.remove(&id)?
        };
        contained(|| {
            if expired.way == Way::Out && self.out.withdraw(id) {
                expired.call.unsent(id, self);
            } else {
                expired.call.expired(id, self);
            }
        });
        None
    }

    /// The frame of the call `id` is written: it waits for its answer from now on.
    fn sent(&self, id: RequestId) {
        if let Some(waiting) = self.lock().calls.get_mut(&id) {
            waiting.way = Way::In;
            waiting.wait = self.moving(Way::In).wait(Instant::now(), waiting.wait.timeout);
        }
    }

    fn moving(&self, way: Way) -> MutexGuard<'_, Moving> {
        match way {
            Way::Out => self.outgoing.lock_or_reset("outgoing frames"),
            Way::In => self.incoming.lock_or_reset("incoming frames"),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Pending<C>> {
        self.pending.lock_ignoring_poison()
    }
}

impl<C> Drop for Transport<C> {
    fn drop(&mut self) {
        self.out.end();
    }
}

/// The other side's output, which tells the transport what arrives.
struct Arriving<C, R> {
    transport: Arc<Transport<C>>,
    input: R,
}

impl<C: Call, R: Read> Read for Arriving<C, R> {
    /// A read timeout is set only to end a peer that went silent, and one that still takes what is sent to it did not.
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = loop {
            let began = Instant::now();
            match self.input.read(buffer) {
                Err(error) if is_timeout(&error) && self.transport.moving(Way::Out).flowed_since(began) => {}
                read => break read?,
            }
        };
        if read > 0 {
            self.transport.moving(Way::In).moved(Instant::now(), read);
        }
        Ok(read)
    }
}

fn is_timeout(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut)
}

fn read_all<C: Call>(
    input: impl Read,
    mut joiner: Option<Joiner>,
    transport: &Arc<Transport<C>>,
    receiver: &dyn Receiver<C>,
    name: &str,
) {
    let arriving = Arriving {
        transport: Arc::clone(transport),
        input,
    };
    let mut input = BufReader::with_capacity(64 * 1024, arriving);
    loop {
        if !input.buffer().is_empty() {
            transport.moving(Way::In).begin(Instant::now(), input.buffer().len());
        }
        let begun = |joiner: &Option<Joiner>| joiner.as_ref().map_or(0, |joiner| joiner.load().0);
        let before = begun(&joiner);
        let read = match &mut joiner {
            Some(joiner) => joiner.read(&mut input),
            None => framing::read(&mut input).map(|body| body.map_or(Joined::End, Joined::Message)),
        };
        let left = begun(&joiner);
        if matches!(read, Ok(Joined::Part)) || left < before {
            transport.moving(Way::In).end_piece(left > 0);
        } else {
            transport.moving(Way::In).end();
        }
        match read {
            Ok(Joined::Message(body)) => contained(|| receiver.receive(transport, &body)),
            Ok(Joined::Part) => {}
            Ok(Joined::End) => break,
            Err(error) if is_timeout(&error) => break,
            Err(error) => {
                ide_core::diag::report(&format!("{name}: frame"), error);
                break;
            }
        }
    }
    transport.close();
    contained(|| receiver.ended());
}

/// Hears what the writer writes.
trait Progress {
    /// A frame starts to be written.
    fn begins(&self) {}
    /// `bytes` more of it were written.
    fn moved(&self, _bytes: usize) {}
    /// It is written, as the call `call` where it is one.
    fn ends(&self, _call: Option<RequestId>) {}
}

/// The transport of a writer, which must not keep it alive.
struct Written<C>(Weak<Transport<C>>);

impl<C: Call> Progress for Written<C> {
    fn begins(&self) {
        if let Some(transport) = self.0.upgrade() {
            let waiting = transport.waiting().0 > 0;
            let mut moving = transport.moving(Way::Out);
            moving.begin(Instant::now(), 0);
            if waiting {
                moving.flows(Instant::now());
            }
        }
    }

    fn moved(&self, bytes: usize) {
        if let Some(transport) = self.0.upgrade() {
            transport.moving(Way::Out).moved(Instant::now(), bytes);
        }
    }

    fn ends(&self, call: Option<RequestId>) {
        if let Some(transport) = self.0.upgrade() {
            transport.moving(Way::Out).end();
            if let Some(call) = call {
                transport.sent(call);
            }
        }
    }
}

/// Writes what is queued until the input ends; an error when the output failed, so the transport closes, after the
/// queue let go of what waited.
fn write_all(mut output: impl Write, queue: &Queue, progress: &impl Progress, name: &str) -> io::Result<()> {
    while let Some(taken) = queue.pop() {
        progress.begins();
        if let Err(error) = write_out(&mut output, taken.out, progress, name) {
            queue.abandon();
            return Err(error);
        }
        progress.ends(taken.call);
    }
    Ok(())
}

fn write_out(output: &mut impl Write, out: Out, progress: &impl Progress, name: &str) -> io::Result<()> {
    match out {
        Out::Frame(bytes) => write_frame(output, &bytes, progress, name),
        Out::Built(build) => {
            let mut built = None;
            contained(|| built = build());
            built.map_or(Ok(()), |bytes| write_frame(output, &bytes, progress, name))
        }
    }
}

/// How much of a frame is written at once: a peer that reads at the floor takes it well within any deadline.
const CHUNK: usize = 4 * 1024;

fn write_frame(output: &mut impl Write, bytes: &[u8], progress: &impl Progress, name: &str) -> io::Result<()> {
    (bytes.chunks(CHUNK))
        .try_for_each(|piece| {
            output.write_all(piece)?;
            progress.moved(piece.len());
            Ok(())
        })
        .and_then(|()| output.flush())
        .inspect_err(|error| {
            if error.kind() != io::ErrorKind::BrokenPipe {
                ide_core::diag::report(name, error);
            }
        })
}

/// Runs `f`; a panic in a caller's callback costs that callback, not the transport.
pub fn contained(f: impl FnOnce()) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
}

#[cfg(test)]
mod tests;
