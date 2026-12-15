//! The streams, the writer queue, and the table of calls waiting for an answer, which the shared timer expires.

use std::collections::HashMap;
use std::io::{self, BufReader, Read, Write};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_process::framing;

use crate::queue::{Build, Held, Out, Queue, Room};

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
    Closed,
}

impl std::fmt::Display for SendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            SendError::Congested => "the other side stopped reading",
            SendError::Closed => "the connection is closed",
        })
    }
}

impl std::error::Error for SendError {}

struct Pending<C> {
    calls: HashMap<RequestId, C>,
    closed: bool,
}

pub struct Transport<C> {
    out: Arc<Queue>,
    pending: Mutex<Pending<C>>,
    next: AtomicI64,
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
        let out = Arc::new(Queue::default());
        let queue = Arc::clone(&out);
        let transport = Arc::new_cyclic(|me| Transport {
            out,
            pending: Mutex::new(Pending {
                calls: HashMap::new(),
                closed: false,
            }),
            next: AtomicI64::new(1),
            me: me.clone(),
        });
        let writer_name = format!("{protocol}-write-{label}");
        let failed = Weak::clone(&transport.me);
        let started = std::thread::Builder::new().name(writer_name.clone()).spawn(move || {
            ide_core::priority::set_qos(ide_core::priority::Qos::UserInitiated);
            if write_all(output, &queue, &writer_name).is_err()
                && let Some(transport) = failed.upgrade()
            {
                transport.close();
            }
        });
        let reader = Arc::clone(&transport);
        let read_name = format!("{protocol}-read-{label}");
        let started = started.and_then(|_| {
            std::thread::Builder::new().name(read_name.clone()).spawn(move || {
                ide_core::priority::set_qos(ide_core::priority::Qos::UserInitiated);
                read_all(input, &reader, &*receiver, &read_name);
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

    /// Queues `frame` and keeps `call` until its answer, `timeout` or the end of the transport. When this returns an
    /// error, `call` is dropped without any of its ends.
    pub fn call(&self, id: RequestId, frame: Vec<u8>, timeout: Duration, call: C) -> Result<(), SendError> {
        self.call_in(Room::Regular, id, frame, timeout, call)
    }

    /// Queues a call as [`call`](Transport::call) does, in the room kept for calls that end or cancel something, so
    /// it gets through while ordinary messages fill the queue.
    pub fn call_control(&self, id: RequestId, frame: Vec<u8>, timeout: Duration, call: C) -> Result<(), SendError> {
        self.call_in(Room::Reserved, id, frame, timeout, call)
    }

    fn call_in(&self, room: Room, id: RequestId, frame: Vec<u8>, timeout: Duration, call: C) -> Result<(), SendError> {
        {
            let mut pending = self.lock();
            if pending.closed {
                return Err(SendError::Closed);
            }
            pending.calls.insert(id, call);
        }
        let held = Held::own(frame.len());
        if let Err(error) = self.out.push(Out::Frame(frame), held, room)
            && self.lock().calls.remove(&id).is_some()
        {
            return Err(error);
        }
        let transport = Weak::clone(&self.me);
        ide_core::timer::after(timeout, move || {
            if let Some(transport) = transport.upgrade() {
                transport.expire(id);
            }
        });
        Ok(())
    }

    /// Queues `frame` without waiting for anything.
    pub fn send(&self, frame: Vec<u8>) -> Result<(), SendError> {
        let held = Held::own(frame.len());
        self.out.push(Out::Frame(frame), held, Room::Regular)
    }

    /// Queues `frame` in the room kept for cancelling a call and answering one of the other side, so it gets through
    /// while ordinary messages fill the queue.
    pub fn send_control(&self, frame: Vec<u8>) -> Result<(), SendError> {
        let held = Held::own(frame.len());
        self.out.push(Out::Frame(frame), held, Room::Reserved)
    }

    /// Queues a frame that `build` makes on the writer thread, in order with every other frame: for a large one,
    /// such as a whole document, which the caller should not spend the time on. `held` is what `build` keeps until
    /// then, which the queue's bound on bytes counts.
    pub fn send_built(&self, held: Held, build: Build) -> Result<(), SendError> {
        self.out.push(Out::Built(build), held, Room::Regular)
    }

    /// The messages that wait for the writer and the payload bytes they hold, data they share counted once.
    pub fn waiting(&self) -> (usize, usize) {
        self.out.load()
    }

    /// The call `id` off the table, to answer or cancel it; `None` when it already ended.
    pub fn take(&self, id: RequestId) -> Option<C> {
        self.lock().calls.remove(&id)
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
            pending.calls.drain().map(|(_, call)| call).collect()
        };
        self.end_input();
        for call in calls {
            contained(|| call.closed());
        }
    }

    /// Expires the call `id` when it still waits for its answer.
    fn expire(&self, id: RequestId) {
        if let Some(call) = self.take(id) {
            contained(|| call.expired(id, self));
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

fn read_all<C: Call>(input: impl Read, transport: &Arc<Transport<C>>, receiver: &dyn Receiver<C>, name: &str) {
    let mut input = BufReader::with_capacity(64 * 1024, input);
    loop {
        match framing::read(&mut input) {
            Ok(Some(body)) => contained(|| receiver.receive(transport, &body)),
            Ok(None) => break,
            // A read timeout is set only to end a peer that went silent, which is no fault.
            Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => break,
            Err(error) => {
                ide_core::diag::report(&format!("{name}: frame"), error);
                break;
            }
        }
    }
    transport.close();
    contained(|| receiver.ended());
}

/// Writes what is queued until the input ends; an error when the output failed, so the transport closes, after the
/// queue let go of what waited.
fn write_all(mut output: impl Write, queue: &Queue, name: &str) -> io::Result<()> {
    while let Some(out) = queue.pop() {
        if let Err(error) = write_out(&mut output, out, name) {
            queue.abandon();
            return Err(error);
        }
    }
    Ok(())
}

fn write_out(output: &mut impl Write, out: Out, name: &str) -> io::Result<()> {
    match out {
        Out::Frame(bytes) => write_frame(output, &bytes, name),
        Out::Built(build) => {
            let mut built = None;
            contained(|| built = build());
            built.map_or(Ok(()), |bytes| write_frame(output, &bytes, name))
        }
    }
}

fn write_frame(output: &mut impl Write, bytes: &[u8], name: &str) -> io::Result<()> {
    output
        .write_all(bytes)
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
mod tests {
    use std::io::{BufRead, PipeReader, PipeWriter};
    use std::sync::mpsc::{Sender, channel};

    use super::*;

    const WAIT: Duration = Duration::from_secs(5);

    #[derive(Debug, PartialEq)]
    enum End {
        Answered(Vec<u8>),
        Expired(RequestId),
        Closed,
    }

    struct Probe(Sender<End>);

    impl Call for Probe {
        fn closed(self) {
            let _ = self.0.send(End::Closed);
        }
        fn expired(self, id: RequestId, transport: &Transport<Self>) {
            let _ = transport.send(framing::frame(format!("cancel {}", id.get()).as_bytes()));
            let _ = self.0.send(End::Expired(id));
        }
    }

    /// Answers the call whose number is the body's first byte; a body starting with `!` panics.
    struct ByFirstByte(Sender<()>);

    impl Receiver<Probe> for ByFirstByte {
        fn receive(&self, transport: &Arc<Transport<Probe>>, body: &[u8]) {
            assert_ne!(body.first(), Some(&b'!'), "a receiver that panics");
            if let Some(probe) = transport.take(RequestId::new(i64::from(body[0]))) {
                let _ = probe.0.send(End::Answered(body[1..].to_vec()));
            }
        }
        fn ended(&self) {
            let _ = self.0.send(());
        }
    }

    struct Peer {
        from_us: BufReader<PipeReader>,
        to_us: Option<PipeWriter>,
    }

    impl Peer {
        fn next(&mut self) -> Vec<u8> {
            framing::read(&mut self.from_us).unwrap().unwrap()
        }
        fn send(&mut self, body: &[u8]) {
            self.to_us.as_mut().unwrap().write_all(&framing::frame(body)).unwrap();
        }
    }

    fn connect() -> (Arc<Transport<Probe>>, Peer, std::sync::mpsc::Receiver<()>) {
        let (input, to_us) = std::io::pipe().unwrap();
        let (from_us, output) = std::io::pipe().unwrap();
        let (ended, ends) = channel();
        let transport = Transport::start(input, output, Arc::new(ByFirstByte(ended)), "rpc", "test").unwrap();
        let peer = Peer {
            from_us: BufReader::new(from_us),
            to_us: Some(to_us),
        };
        (transport, peer, ends)
    }

    #[test]
    fn a_panicking_builder_skips_only_its_frame_and_the_writer_continues() {
        let mut bytes = Vec::new();
        let broken = Out::Built(Box::new(|| panic!("builder failed")));
        write_out(&mut bytes, broken, "test").unwrap();
        assert!(bytes.is_empty());
        let frame = framing::frame(b"next");
        write_out(&mut bytes, Out::Frame(frame.clone()), "test").unwrap();
        assert_eq!(bytes, frame);
    }

    #[test]
    fn answers_reach_their_calls_in_any_order_and_a_panicking_receiver_costs_one_frame() {
        let (transport, mut peer, _) = connect();
        let (tx, rx) = channel();
        let (one, two) = (transport.next_id(), transport.next_id());
        transport
            .call(one, framing::frame(b"one"), WAIT, Probe(tx.clone()))
            .unwrap();
        transport.call(two, framing::frame(b"two"), WAIT, Probe(tx)).unwrap();
        assert_eq!(peer.next(), b"one");
        assert_eq!(peer.next(), b"two");
        peer.send(b"!");
        peer.send(&[2, b'b']);
        peer.send(&[1, b'a']);
        assert_eq!(rx.recv_timeout(WAIT).unwrap(), End::Answered(vec![b'b']));
        assert_eq!(rx.recv_timeout(WAIT).unwrap(), End::Answered(vec![b'a']));
    }

    #[test]
    fn a_late_call_expires_once_and_its_late_answer_is_ignored() {
        let (transport, mut peer, _) = connect();
        let (tx, rx) = channel();
        let id = transport.next_id();
        transport
            .call(id, framing::frame(b"slow"), Duration::from_millis(30), Probe(tx))
            .unwrap();
        assert_eq!(rx.recv_timeout(WAIT).unwrap(), End::Expired(id));
        assert_eq!(peer.next(), b"slow");
        assert_eq!(peer.next(), format!("cancel {}", id.get()).as_bytes());
        peer.send(&[u8::try_from(id.get()).unwrap(), b'x']);
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
    }

    #[test]
    fn a_peer_silent_past_the_read_timeout_ends_the_transport() {
        let (ours, _theirs) = std::os::unix::net::UnixStream::pair().unwrap();
        ours.set_read_timeout(Some(Duration::from_millis(30))).unwrap();
        let (ended, ends) = channel();
        let output = ours.try_clone().unwrap();
        let transport: Arc<Transport<Probe>> =
            Transport::start(ours, output, Arc::new(ByFirstByte(ended)), "rpc", "test").unwrap();
        ends.recv_timeout(WAIT).unwrap();
        assert!(!transport.is_open());
    }

    #[test]
    fn the_end_of_the_stream_closes_waiting_calls_and_refuses_new_ones() {
        let (transport, mut peer, ends) = connect();
        let (tx, rx) = channel();
        let id = transport.next_id();
        transport
            .call(id, framing::frame(b"a"), WAIT, Probe(tx.clone()))
            .unwrap();
        peer.to_us = None;
        assert_eq!(rx.recv_timeout(WAIT).unwrap(), End::Closed);
        ends.recv_timeout(WAIT).unwrap();
        assert!(!transport.is_open());
        assert_eq!(
            transport.call(transport.next_id(), framing::frame(b"b"), WAIT, Probe(tx)),
            Err(SendError::Closed)
        );
    }

    #[test]
    fn ending_the_input_writes_what_was_queued_first() {
        let (transport, mut peer, _) = connect();
        transport.send(framing::frame(b"last")).unwrap();
        transport.end_input();
        assert_eq!(peer.next(), b"last");
        let mut rest = String::new();
        assert_eq!(peer.from_us.read_line(&mut rest).unwrap(), 0);
    }

    #[test]
    fn the_writer_ends_after_the_queued_frames_even_when_the_queue_was_full() {
        let queue = Queue::default();
        while queue
            .push(Out::Frame(b"a".to_vec()), Held::own(1), Room::Regular)
            .is_ok()
        {}
        queue.end();
        let mut written = Vec::new();
        write_all(&mut written, &queue, "test").unwrap();
        assert_eq!(written.len(), crate::queue::FRAMES);
        assert_eq!(queue.load(), (0, 0));
    }

    #[test]
    fn a_frame_built_by_the_writer_keeps_its_place_in_the_queue() {
        let (transport, mut peer, _) = connect();
        transport.send(framing::frame(b"first")).unwrap();
        transport
            .send_built(Held::own(5), Box::new(|| Some(framing::frame(b"built"))))
            .unwrap();
        transport.send_built(Held::own(0), Box::new(|| None)).unwrap();
        transport.send(framing::frame(b"last")).unwrap();
        assert_eq!(peer.next(), b"first");
        assert_eq!(peer.next(), b"built");
        assert_eq!(peer.next(), b"last");
    }

    #[test]
    fn nothing_is_sent_once_the_transport_closed() {
        let (transport, _peer, _) = connect();
        transport.close();
        assert_eq!(transport.send(framing::frame(b"late")), Err(SendError::Closed));
    }

    #[test]
    fn closing_twice_and_then_the_end_of_the_stream_end_each_waiting_call_once() {
        let (transport, mut peer, ends) = connect();
        let (tx, rx) = channel();
        let id = transport.next_id();
        transport.call(id, framing::frame(b"a"), WAIT, Probe(tx)).unwrap();
        transport.close();
        transport.close();
        assert_eq!(rx.recv_timeout(WAIT).unwrap(), End::Closed);
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
        assert!(!transport.is_open());
        assert_eq!(peer.next(), b"a");
        peer.to_us = None;
        ends.recv_timeout(WAIT).unwrap();
        assert!(ends.recv_timeout(Duration::from_millis(100)).is_err());
        assert_eq!(transport.send(framing::frame(b"late")), Err(SendError::Closed));
    }

    #[test]
    fn an_output_that_fails_closes_its_call_at_once_and_refuses_what_follows() {
        let (input, to_us) = std::io::pipe().unwrap();
        let output = ide_core::testing::FailingWriter::after(0, io::ErrorKind::BrokenPipe);
        let (ended, _ends) = channel();
        let transport = Transport::start(input, output.clone(), Arc::new(ByFirstByte(ended)), "rpc", "test").unwrap();
        let (tx, rx) = channel();
        let id = transport.next_id();
        transport
            .call(id, framing::frame(b"lost"), Duration::from_secs(600), Probe(tx.clone()))
            .unwrap();
        assert_eq!(rx.recv_timeout(WAIT).unwrap(), End::Closed);
        assert!(!transport.is_open());
        assert_eq!(
            transport.call(transport.next_id(), framing::frame(b"next"), WAIT, Probe(tx)),
            Err(SendError::Closed)
        );
        assert_eq!(transport.send(framing::frame(b"next")), Err(SendError::Closed));
        assert!(output.taken().is_empty());
        drop(to_us);
    }

    #[test]
    fn a_congested_writer_refuses_calls_at_once_and_keeps_the_transport() {
        let (input, _to_us) = std::io::pipe().unwrap();
        let (_unread, output) = std::io::pipe().unwrap();
        let (ended, _ends) = channel();
        let transport = Transport::start(input, output, Arc::new(ByFirstByte(ended)), "rpc", "test").unwrap();
        let frame = framing::frame(&[b'x'; 1024]);
        let mut sent = 0;
        while transport.send(frame.clone()) == Ok(()) {
            sent += 1;
            assert!(sent < 100_000, "the queue never filled");
        }
        assert!(sent >= crate::queue::FRAMES);
        let (tx, rx) = channel();
        let id = transport.next_id();
        assert_eq!(transport.call(id, frame, WAIT, Probe(tx)), Err(SendError::Congested));
        assert!(transport.take(id).is_none());
        assert!(rx.try_recv().is_err());
        assert!(transport.is_open());
    }

    #[test]
    fn a_slow_reader_bounds_the_bytes_waiting_and_cancelling_and_ending_still_get_through() {
        let (transport, mut peer, _) = connect();
        let large = framing::frame(&vec![b'x'; 4 << 20]);
        let mut sent = 0;
        while transport.send(large.clone()) == Ok(()) {
            sent += 1;
            assert!(sent < 1000, "the bytes never filled the queue");
        }
        let (frames, bytes) = transport.waiting();
        assert!(bytes <= crate::queue::BYTES, "{bytes} bytes wait");
        assert!(frames < crate::queue::FRAMES);
        let beyond = Held::own(crate::queue::BYTES - bytes + 1);
        let late = transport.send_built(beyond, Box::new(|| Some(framing::frame(b"late"))));
        assert_eq!(late, Err(SendError::Congested), "a lazily built message is bounded too");
        let (tx, rx) = channel();
        let refused = transport.next_id();
        assert_eq!(
            transport.call(
                refused,
                framing::frame(&vec![b'a'; crate::queue::BYTES - bytes + 1]),
                WAIT,
                Probe(tx.clone())
            ),
            Err(SendError::Congested)
        );
        let end = transport.next_id();
        transport
            .call_control(end, framing::frame(b"end"), WAIT, Probe(tx))
            .expect("ending finds its room");
        transport
            .send_control(framing::frame(b"cancel"))
            .expect("cancelling finds its room");
        transport.end_input();
        for _ in 0..sent {
            assert_eq!(peer.next().len(), 4 << 20);
        }
        assert_eq!(peer.next(), b"end");
        assert_eq!(peer.next(), b"cancel");
        assert_eq!(transport.waiting(), (0, 0));
        peer.send(&[u8::try_from(end.get()).unwrap(), b'!']);
        assert_eq!(rx.recv_timeout(WAIT).unwrap(), End::Answered(vec![b'!']));
    }

    #[test]
    fn taking_a_call_twice_finds_it_once() {
        let (transport, _peer, _) = connect();
        let (tx, _rx) = channel();
        let id = transport.next_id();
        transport.call(id, framing::frame(b"a"), WAIT, Probe(tx)).unwrap();
        assert!(transport.take(id).is_some());
        assert!(transport.take(id).is_none());
    }
}
