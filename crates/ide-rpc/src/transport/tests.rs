use std::io::{BufRead, PipeReader, PipeWriter};
use std::sync::mpsc::{Sender, channel};

use super::*;

const WAIT: Duration = Duration::from_secs(5);

#[derive(Debug, PartialEq)]
enum End {
    Answered(Vec<u8>),
    Expired(RequestId),
    Unsent(RequestId),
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
    fn unsent(self, id: RequestId, _: &Transport<Self>) {
        let _ = self.0.send(End::Unsent(id));
    }
}

/// Nobody who hears what the writer writes.
struct Unheard;

impl Progress for Unheard {}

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
    write_out(&mut bytes, broken, &Unheard, "test").unwrap();
    assert!(bytes.is_empty());
    let frame = framing::frame(b"next");
    write_out(&mut bytes, Out::Frame(frame.clone()), &Unheard, "test").unwrap();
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
        .push(Out::Frame(b"a".to_vec()), Held::own(1), Place::ordinary(), None)
        .is_ok()
    {}
    queue.end();
    let mut written = Vec::new();
    write_all(&mut written, &queue, &Unheard, "test").unwrap();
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

/// An input the test feeds chunk by chunk; it says when the reader asks for the next one, so the last was counted.
struct Fed {
    asked: Sender<()>,
    chunks: std::sync::mpsc::Receiver<Vec<u8>>,
}

impl Read for Fed {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let _ = self.asked.send(());
        let Ok(chunk) = self.chunks.recv() else { return Ok(0) };
        buffer[..chunk.len()].copy_from_slice(&chunk);
        Ok(chunk.len())
    }
}

/// An output that takes a piece only when the test lets it.
struct Gated {
    asked: Sender<()>,
    let_go: std::sync::mpsc::Receiver<()>,
}

impl Write for Gated {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let _ = self.asked.send(());
        match self.let_go.recv() {
            Ok(()) => Ok(buffer.len()),
            Err(_) => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_call_outlasts_its_deadline_while_a_frame_arrives_and_expires_once_the_peer_is_silent() {
    let (asked, asks) = channel();
    let (feed, chunks) = channel();
    let (from_us, output) = std::io::pipe().unwrap();
    let (ended, _ends) = channel();
    let receiver = Arc::new(ByFirstByte(ended));
    let transport = Transport::start(Fed { asked, chunks }, output, receiver, "rpc", "test").unwrap();
    let mut from_us = BufReader::new(from_us);
    let (tx, rx) = channel();
    let id = transport.next_id();
    let long = Duration::from_secs(600);
    transport.call(id, framing::frame(b"ask"), long, Probe(tx)).unwrap();
    transport.send(framing::frame(b"after it")).unwrap();
    for _ in 0..2 {
        framing::read(&mut from_us).unwrap().unwrap();
    }
    asks.recv_timeout(WAIT).unwrap();
    let written = Instant::now();
    let answer = framing::frame(&vec![u8::try_from(id.get()).unwrap(); 4096]);
    feed.send(answer[..2048].to_vec()).unwrap();
    asks.recv_timeout(WAIT).unwrap();
    assert!(
        transport.look(id, written + long).is_some(),
        "half of the answer is there"
    );
    assert!(rx.try_recv().is_err());
    assert!(transport.look(id, Instant::now() + long).is_none());
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), End::Expired(id));
}

#[test]
fn a_call_that_never_left_the_queue_is_taken_back_and_one_being_written_expires() {
    let (input, _to_us) = std::io::pipe().unwrap();
    let (asked, asks) = channel();
    let (_let_go, held) = channel();
    let (ended, _ends) = channel();
    let output = Gated { asked, let_go: held };
    let transport = Transport::start(input, output, Arc::new(ByFirstByte(ended)), "rpc", "test").unwrap();
    let (tx, rx) = channel();
    let (first, second) = (transport.next_id(), transport.next_id());
    let long = Duration::from_secs(600);
    transport
        .call(first, framing::frame(b"a"), long, Probe(tx.clone()))
        .unwrap();
    asks.recv_timeout(WAIT).unwrap();
    transport.call(second, framing::frame(b"b"), long, Probe(tx)).unwrap();
    assert_eq!(transport.waiting().0, 1);
    assert!(transport.look(second, Instant::now() + long).is_none());
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), End::Unsent(second));
    assert_eq!(transport.waiting().0, 0, "no second copy follows behind it");
    assert!(transport.look(first, Instant::now() + long).is_none());
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), End::Expired(first));
}

#[test]
fn a_call_waits_while_its_own_frame_is_still_being_written() {
    let (input, _to_us) = std::io::pipe().unwrap();
    let (asked, asks) = channel();
    let (let_go, held) = channel();
    let (ended, _ends) = channel();
    let output = Gated { asked, let_go: held };
    let transport = Transport::start(input, output, Arc::new(ByFirstByte(ended)), "rpc", "test").unwrap();
    let (tx, rx) = channel();
    let id = transport.next_id();
    let long = Duration::from_secs(600);
    transport.call(id, vec![b'x'; CHUNK * 3], long, Probe(tx)).unwrap();
    asks.recv_timeout(WAIT).unwrap();
    let begun = Instant::now();
    let_go.send(()).unwrap();
    asks.recv_timeout(WAIT).unwrap();
    assert!(transport.look(id, begun + long).is_some(), "a piece was taken since");
    assert!(rx.try_recv().is_err());
}

/// Keeps what it receives, for the test to read.
struct Keeps(Sender<Vec<u8>>);

impl Receiver<Probe> for Keeps {
    fn receive(&self, _: &Arc<Transport<Probe>>, body: &[u8]) {
        let _ = self.0.send(body.to_vec());
    }
    fn ended(&self) {
        let _ = self.0.send(b"ended".to_vec());
    }
}

/// A transport that joins and whose other side the test writes; what it receives comes on the receiver.
fn joining() -> (
    Arc<Transport<Probe>>,
    PipeWriter,
    std::sync::mpsc::Receiver<Vec<u8>>,
    PipeReader,
) {
    let (input, to_us) = std::io::pipe().unwrap();
    let (from_us, output) = std::io::pipe().unwrap();
    let (heard, hears) = channel();
    let transport = Transport::start_joining(input, output, Arc::new(Keeps(heard)), "rpc", "test").unwrap();
    (transport, to_us, hears, from_us)
}

#[test]
fn a_ping_passes_a_large_message_under_way_which_arrives_whole() {
    let (transport, _to_us, _, from_us) = joining();
    let mut from_us = BufReader::new(from_us);
    transport.send_in_pieces(None);
    let large: Vec<u8> = (0..pieces::SIZE * 3 + 7)
        .map(|at| u8::try_from(at % 251).unwrap())
        .collect();
    transport.send(framing::frame(&large)).unwrap();
    let mut joiner = Joiner::new(Limits::STANDARD);
    // The pipe holds less than a piece, so the writer is inside the first two while the test reads the first.
    assert_eq!(joiner.read(&mut from_us).unwrap(), Joined::Part);
    transport
        .send_at(Place::control().urgent(), framing::frame(b"ping"))
        .unwrap();
    let mut pieces_before = 1;
    let ping = loop {
        match joiner.read(&mut from_us).unwrap() {
            Joined::Part => pieces_before += 1,
            joined => break joined,
        }
    };
    assert_eq!(ping, Joined::Message(b"ping".to_vec()));
    assert!(pieces_before < 4, "before the large one was through");
    let whole = loop {
        if let Joined::Message(body) = joiner.read(&mut from_us).unwrap() {
            break body;
        }
    };
    assert!(whole == large, "the pieces are in their order");
}

#[test]
fn a_piece_that_does_not_fit_ends_the_connection_alone() {
    let (transport, mut to_us, hears, _from_us) = joining();
    to_us.write_all(&pieces::piece(1, 4, b"ab")).unwrap();
    to_us.write_all(&pieces::piece(1, 4, b"cd")).unwrap();
    assert_eq!(hears.recv_timeout(WAIT).unwrap(), b"abcd");
    to_us
        .write_all(&pieces::piece(2, Limits::STANDARD.total + 1, b"ab"))
        .unwrap();
    assert_eq!(hears.recv_timeout(WAIT).unwrap(), b"ended");
    assert!(!transport.is_open());
}

#[test]
fn a_frame_stays_whole_until_the_other_side_says_it_joins() {
    let (transport, _to_us, _, from_us) = joining();
    let mut from_us = BufReader::new(from_us);
    transport.send(framing::frame(&vec![b'x'; pieces::SIZE + 1])).unwrap();
    let head = framing::read_head(&mut from_us).unwrap().unwrap();
    assert_eq!((head.length, head.part), (pieces::SIZE + 1, None));
    assert!(!transport.carries(framing::MAX_MESSAGE + 1));
    transport.send_in_pieces(None);
    assert!(transport.carries(framing::MAX_MESSAGE + 1));
}

#[test]
fn the_other_side_s_lower_limits_hold() {
    let (transport, _to_us, _, from_us) = joining();
    let mut from_us = BufReader::new(from_us);
    transport.send_in_pieces(Some(8));
    transport.limit(100);
    assert!(transport.carries(100) && !transport.carries(101));
    transport.send(framing::frame(b"more than eight")).unwrap();
    let head = framing::read_head(&mut from_us).unwrap().unwrap();
    assert!(head.length <= 8 && head.part.is_some());
}

/// An input that times out whenever the test says so.
struct TimesOut(Sender<()>, std::sync::mpsc::Receiver<()>);

impl Read for TimesOut {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        let _ = self.0.send(());
        self.1.recv().map_or(Ok(0), |()| Err(io::ErrorKind::WouldBlock.into()))
    }
}

#[test]
fn a_silent_peer_that_takes_a_large_frame_is_kept_until_it_takes_no_more() {
    let (read, reads) = channel();
    let (time_out, timeouts) = channel();
    let (asked, asks) = channel();
    let (let_go, gate) = channel();
    let (ended, ends) = channel();
    let output = Gated { asked, let_go: gate };
    let receiver = Arc::new(ByFirstByte(ended));
    let transport = Transport::start(TimesOut(read, timeouts), output, receiver, "rpc", "test").unwrap();
    reads.recv_timeout(WAIT).unwrap();
    transport.send(framing::frame(&vec![b'x'; 4 * CHUNK])).unwrap();
    for _ in 0..2 {
        asks.recv_timeout(WAIT).unwrap();
        let_go.send(()).unwrap();
    }
    asks.recv_timeout(WAIT).unwrap();
    time_out.send(()).unwrap();
    reads.recv_timeout(WAIT).unwrap();
    assert!(transport.is_open(), "it took a part of the frame meanwhile");
    time_out.send(()).unwrap();
    ends.recv_timeout(WAIT).unwrap();
    assert!(!transport.is_open());
}

#[test]
fn a_call_outlasts_its_deadline_while_the_pieces_of_its_answer_arrive() {
    let (asked, asks) = channel();
    let (feed, chunks) = channel();
    let (from_us, output) = std::io::pipe().unwrap();
    let (ended, _ends) = channel();
    let receiver = Arc::new(ByFirstByte(ended));
    let transport = Transport::start_joining(Fed { asked, chunks }, output, receiver, "rpc", "test").unwrap();
    let (tx, rx) = channel();
    let id = transport.next_id();
    let long = Duration::from_secs(600);
    transport.call(id, framing::frame(b"ask"), long, Probe(tx)).unwrap();
    framing::read(&mut BufReader::new(from_us)).unwrap().unwrap();
    asks.recv_timeout(WAIT).unwrap();
    let written = Instant::now();
    let body = [u8::try_from(id.get()).unwrap()].repeat(4096);
    let (first, second) = (
        pieces::piece(1, 4096, &body[..2048]),
        pieces::piece(1, 4096, &body[2048..]),
    );
    for chunk in [first.as_slice(), &second[..1024]] {
        feed.send(chunk.to_vec()).unwrap();
        asks.recv_timeout(WAIT).unwrap();
    }
    assert!(transport.look(id, written + long).is_some(), "its second piece arrives");
    feed.send(second[1024..].to_vec()).unwrap();
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), End::Answered(body[1..].to_vec()));
}

#[test]
fn the_time_between_two_whole_pieces_counts_as_moving() {
    const GAP: Duration = Duration::from_millis(50);
    let (asked, asks) = channel();
    let (feed, chunks) = channel();
    let (ended, _ends) = channel();
    let receiver = Arc::new(ByFirstByte(ended));
    let transport = Transport::start_joining(Fed { asked, chunks }, std::io::sink(), receiver, "rpc", "test").unwrap();
    asks.recv_timeout(WAIT).unwrap();
    let body = [9; 6144];
    for part in body.chunks(2048).take(2) {
        feed.send(pieces::piece(1, body.len(), part)).unwrap();
        // The next read is asked for only once the piece was taken in.
        asks.recv_timeout(WAIT).unwrap();
        std::thread::sleep(GAP);
    }
    assert!(transport.moving(Way::In).total() >= GAP);
}

#[test]
fn a_message_above_the_other_sides_limit_is_refused_and_the_next_goes_out() {
    let (transport, mut peer, _) = connect();
    let large = || framing::frame(&[b'x'; 2000]);
    transport.limit(1000);
    assert_eq!(transport.send_control(large()), Err(SendError::TooLarge));
    let (tx, rx) = channel();
    let called = transport.call(transport.next_id(), large(), WAIT, Probe(tx));
    assert_eq!(called, Err(SendError::TooLarge));
    assert!(rx.recv().is_err(), "the call is dropped without an end");
    transport.send(framing::frame(b"small")).unwrap();
    assert_eq!(peer.next(), b"small");
}
