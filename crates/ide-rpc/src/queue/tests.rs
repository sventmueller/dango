use super::*;

fn frame(bytes: usize) -> (Out, Held) {
    (Out::Frame(vec![b'x'; bytes]), Held::own(bytes))
}

fn push(queue: &Queue, bytes: usize, place: Place) -> Result<(), SendError> {
    let (out, held) = frame(bytes);
    queue.push(out, held, place, None)
}

fn built(queue: &Queue, held: Held) -> Result<(), SendError> {
    queue.push(Out::Built(Box::new(|| None)), held, Place::ordinary(), None)
}

#[test]
fn messages_are_bounded_by_count_and_cancelling_keeps_its_room() {
    let queue = Queue::default();
    for _ in 0..FRAMES {
        push(&queue, 1, Place::ordinary()).unwrap();
    }
    assert_eq!(push(&queue, 1, Place::ordinary()), Err(SendError::Congested));
    for _ in 0..RESERVED {
        push(&queue, 60, Place::control()).expect("cancelling and answering find room");
    }
    assert_eq!(push(&queue, 60, Place::control()), Err(SendError::Congested));
    assert_eq!(queue.load(), (FRAMES + RESERVED, FRAMES + RESERVED * 60));
    queue.pop().unwrap();
    assert_eq!(
        push(&queue, 1, Place::ordinary()),
        Err(SendError::Congested),
        "the reserved room is not an ordinary message's"
    );
}

#[test]
fn messages_are_bounded_by_the_bytes_they_hold_and_cancelling_still_fits() {
    let queue = Queue::default();
    let part = BYTES / 4;
    for _ in 0..4 {
        push(&queue, part, Place::ordinary()).unwrap();
    }
    assert_eq!(push(&queue, 1, Place::ordinary()), Err(SendError::Congested));
    assert_eq!(
        built(&queue, Held::own(1)),
        Err(SendError::Congested),
        "a lazily built message counts too"
    );
    push(&queue, 60, Place::control()).expect("a cancel fits beside a queue full of bytes");
    assert_eq!(queue.load(), (5, BYTES + 60));
    queue.pop().unwrap();
    assert_eq!(
        push(&queue, part, Place::ordinary()),
        Err(SendError::Congested),
        "the cancel's bytes count"
    );
    push(&queue, part - 60, Place::ordinary()).unwrap();
    assert_eq!(queue.load(), (5, BYTES));
}

#[test]
fn one_larger_message_is_taken_into_an_empty_queue_and_cancelling_still_fits() {
    let queue = Queue::default();
    push(&queue, BYTES * 2, Place::ordinary()).expect("one large document still goes");
    assert_eq!(push(&queue, 1, Place::ordinary()), Err(SendError::Congested));
    push(&queue, 60, Place::control()).expect("a cancel fits behind it");
    push(&queue, 60, Place::control()).expect("and another within the reserved bytes");
    assert_eq!(
        push(&queue, RESERVED_BYTES, Place::control()),
        Err(SendError::Congested),
        "the reserved bytes are bounded too"
    );
}

#[test]
fn beside_one_large_answer_small_answers_and_news_fit_and_a_second_large_one_does_not() {
    let queue = Queue::default();
    push(&queue, BYTES + 1, Place::control()).expect("one large answer always goes");
    push(&queue, 60, Place::control().urgent()).expect("a sign of life is answered meanwhile");
    push(&queue, 60, Place::ordinary()).expect("and news of a session waits behind it");
    assert_eq!(
        push(&queue, RESERVED_BYTES + 1, Place::control()),
        Err(SendError::Congested)
    );
    push(&queue, 60, Place::control()).expect("which its client is told");
    for _ in 0..3 {
        queue.pop().unwrap();
    }
    push(&queue, BYTES + 1, Place::control()).expect("once the first is written the next goes");
    while queue.load().0 > 0 {
        queue.pop().unwrap();
    }
    let state = queue.state.lock().unwrap();
    assert_eq!((state.bytes, state.reserved_bytes, state.large), (0, 0, 0));
}

#[test]
fn large_answers_that_fit_together_leave_the_ordinary_messages_their_room() {
    let queue = Queue::default();
    let part = BYTES / 2;
    push(&queue, part, Place::control()).unwrap();
    push(&queue, part, Place::control()).unwrap();
    assert_eq!(push(&queue, part, Place::control()), Err(SendError::Congested));
    push(&queue, 60, Place::ordinary()).expect("news still fits");
}

#[test]
fn a_lazily_built_message_counts_what_its_caller_says_until_the_writer_takes_it() {
    let queue = Queue::default();
    built(&queue, Held::own(BYTES - 10)).unwrap();
    assert_eq!(queue.load(), (1, BYTES - 10));
    assert_eq!(push(&queue, 11, Place::ordinary()), Err(SendError::Congested));
    push(&queue, 10, Place::ordinary()).unwrap();
    assert!(matches!(queue.pop().map(|taken| taken.out), Some(Out::Built(_))));
    assert_eq!(queue.load(), (1, 10));
}

#[test]
fn a_shared_buffer_counts_once_at_its_largest_until_the_last_message_holding_it_leaves() {
    let queue = Queue::default();
    let text: Arc<str> = Arc::from("a document");
    let held = Held::of_arc(&text, BYTES / 2);
    for _ in 0..10 {
        built(&queue, held).expect("the same buffer again adds nothing");
    }
    assert_eq!(queue.load(), (10, BYTES / 2));
    built(&queue, Held::shared(7, 100)).unwrap();
    built(&queue, Held::shared(7, 300)).unwrap();
    assert_eq!(queue.load(), (12, BYTES / 2 + 300), "a key counts at its largest size");
    assert_eq!(built(&queue, Held::own(BYTES / 2)), Err(SendError::Congested));
    for _ in 0..9 {
        queue.pop().unwrap();
    }
    assert_eq!(queue.load(), (3, BYTES / 2 + 300), "still held by one message");
    queue.pop().unwrap();
    assert_eq!(queue.load(), (2, 300));
    queue.pop().unwrap();
    queue.pop().unwrap();
    assert_eq!(queue.load(), (0, 0));
}

#[test]
fn an_ended_queue_hands_out_what_waits_and_an_abandoned_one_lets_it_go() {
    let queue = Queue::default();
    push(&queue, 5, Place::ordinary()).unwrap();
    queue.end();
    assert_eq!(push(&queue, 5, Place::control()), Err(SendError::Closed));
    assert!(queue.pop().is_some());
    assert!(queue.pop().is_none());

    let queue = Queue::default();
    push(&queue, 5, Place::ordinary()).unwrap();
    built(&queue, Held::shared(1, 9)).unwrap();
    push(&queue, 5, Place::control()).unwrap();
    queue.abandon();
    assert_eq!(queue.load(), (0, 0));
    assert!(queue.pop().is_none());
    assert_eq!(push(&queue, 5, Place::ordinary()), Err(SendError::Closed));
}

#[test]
fn the_writer_waiting_for_a_message_wakes_when_one_comes_or_the_queue_ends() {
    let queue = Arc::new(Queue::default());
    let writer = {
        let queue = Arc::clone(&queue);
        std::thread::spawn(move || {
            let mut taken = 0;
            while queue.pop().is_some() {
                taken += 1;
            }
            taken
        })
    };
    push(&queue, 5, Place::ordinary()).unwrap();
    push(&queue, 5, Place::control()).unwrap();
    queue.end();
    assert_eq!(writer.join().unwrap(), 2);
}

#[test]
fn a_panic_halfway_through_a_change_leaves_counts_that_match_what_waits() {
    let queue = Arc::new(Queue::default());
    push(&queue, 10, Place::ordinary()).unwrap();
    let data: Arc<[u8]> = Arc::from(vec![0; 40]);
    built(&queue, Held::of_arc(&data, 40)).unwrap();
    built(&queue, Held::of_arc(&data, 40)).unwrap();
    push(&queue, 5, Place::control()).unwrap();
    let held = Arc::clone(&queue);
    let _ = std::thread::spawn(move || {
        let mut state = held.state.lock().unwrap();
        state.bytes = BYTES;
        state.reserved_bytes += 1;
        state.shared.clear();
        panic!("halfway");
    })
    .join();
    assert_eq!(queue.load(), (4, 55), "the counts follow the waiting messages again");
    assert!(!queue.state.is_poisoned());
    for _ in 0..4 {
        queue.pop().unwrap();
    }
    let state = queue.state.lock().unwrap();
    assert_eq!((state.bytes, state.reserved_bytes, state.shared.len()), (0, 0, 0));
}

/// Queues a message of one byte, `name`, at `place`.
fn line_up(queue: &Queue, name: u8, place: Place) {
    queue
        .push(
            Out::Frame(vec![name]),
            Held::own(1),
            place,
            Some(RequestId::new(i64::from(name))),
        )
        .unwrap();
}

/// The messages that wait, in the order the writer takes them.
fn order(queue: &Queue) -> String {
    queue.end();
    let names = std::iter::from_fn(|| queue.pop()).map(|taken| match taken.out {
        Out::Frame(bytes) => char::from(bytes[0]),
        Out::Built(_) => '?',
    });
    names.collect()
}

#[test]
fn what_is_urgent_overtakes_what_waits_in_the_order_it_came_and_the_rest_keeps_its_own() {
    let queue = Queue::default();
    line_up(&queue, b'a', Place::ordinary());
    line_up(&queue, b'b', Place::control());
    line_up(&queue, b'1', Place::control().urgent());
    line_up(&queue, b'2', Place::ordinary().urgent());
    line_up(&queue, b'c', Place::ordinary());
    assert_eq!(order(&queue), "12abc");
}

#[test]
fn an_urgent_message_stays_behind_its_own_line_and_ahead_of_the_others() {
    let queue = Queue::default();
    line_up(&queue, b'a', Place::ordinary().in_line(7));
    line_up(&queue, b'b', Place::ordinary().in_line(8));
    line_up(&queue, b'c', Place::ordinary());
    line_up(&queue, b'7', Place::control().in_line(7).urgent());
    line_up(&queue, b'p', Place::control().urgent());
    assert_eq!(
        order(&queue),
        "pa7bc",
        "a ping passes the urgent message its line holds up"
    );
}

#[test]
fn urgent_messages_without_end_do_not_hold_up_a_waiting_one_for_good() {
    let queue = Queue::default();
    line_up(&queue, b'a', Place::ordinary());
    for _ in 0..=OVERTAKEN {
        line_up(&queue, b'.', Place::ordinary().urgent());
    }
    let written = order(&queue);
    assert_eq!(written.find('a'), Some(OVERTAKEN));
}

#[test]
fn a_withdrawn_message_is_not_written_and_frees_its_room() {
    let queue = Queue::default();
    line_up(&queue, b'a', Place::ordinary());
    line_up(&queue, b'b', Place::control());
    assert!(queue.withdraw(RequestId::new(i64::from(b'b'))));
    assert!(!queue.withdraw(RequestId::new(i64::from(b'b'))));
    assert_eq!(queue.load(), (1, 1));
    assert_eq!(queue.state.lock().unwrap().reserved_bytes, 0);
    assert_eq!(order(&queue), "a");
}

/// A frame of `bytes` bytes `name`, queued as the call `name`.
fn large(queue: &Queue, name: u8, bytes: usize, place: Place) {
    let frame = framing::frame(&vec![name; bytes]);
    let held = Held::own(frame.len());
    let call = Some(RequestId::new(i64::from(name)));
    queue.push(Out::Frame(frame), held, place, call).unwrap();
}

/// What the writer takes next: the bytes of its frame's body by their name, whether they are a part, and the call the
/// frame ends.
fn next(queue: &Queue) -> (char, usize, bool, bool) {
    let taken = queue.pop().unwrap();
    let Out::Frame(frame) = taken.out else {
        panic!("a frame");
    };
    let mut reader = frame.as_slice();
    let head = framing::read_head(&mut reader).unwrap().unwrap();
    let name = reader.first().map_or('-', |name| char::from(*name));
    (name, head.length, head.part.is_some(), taken.call.is_some())
}

#[test]
fn what_is_urgent_passes_between_the_pieces_of_a_message_and_nothing_else_does() {
    let queue = Queue::default();
    queue.cut_at(10);
    large(&queue, b'a', 25, Place::ordinary().in_line(7));
    large(&queue, b'b', 10, Place::ordinary());
    assert_eq!(next(&queue), ('a', 10, true, false));
    large(&queue, b'7', 1, Place::control().in_line(7).urgent());
    large(&queue, b'p', 15, Place::control().urgent());
    large(&queue, b'c', 1, Place::ordinary());
    assert_eq!(next(&queue), ('p', 10, true, false), "a large urgent one too");
    assert_eq!(next(&queue), ('p', 5, true, true));
    assert_eq!(next(&queue), ('a', 10, true, false));
    assert_eq!(next(&queue), ('a', 5, true, true), "sent with its last piece");
    assert_eq!(next(&queue), ('7', 1, false, true), "its own line waits for it");
    assert_eq!(next(&queue), ('b', 10, false, true), "one that fits stays whole");
    assert_eq!(next(&queue), ('c', 1, false, true));
    assert_eq!(queue.load(), (0, 0));
}

#[test]
fn a_message_in_pieces_holds_its_bytes_until_the_last_and_moves_on_between_urgent_ones() {
    let queue = Queue::default();
    queue.cut_at(10);
    large(&queue, b'a', 25, Place::ordinary());
    let held = queue.load();
    assert_eq!(next(&queue), ('a', 10, true, false));
    assert_eq!(queue.load(), held);
    for _ in 0..=OVERTAKEN {
        large(&queue, b'p', 1, Place::control().urgent());
    }
    let passed = std::iter::from_fn(|| Some(next(&queue))).take_while(|taken| taken.0 == 'p');
    assert_eq!(passed.count(), OVERTAKEN, "then its next piece");
}

#[test]
fn a_begun_message_taken_back_tells_the_other_side() {
    let queue = Queue::default();
    queue.cut_at(10);
    large(&queue, b'a', 25, Place::ordinary());
    large(&queue, b'b', 1, Place::ordinary());
    let mut joiner = pieces::Joiner::new(pieces::Limits::STANDARD);
    let mut read = || {
        let Out::Frame(frame) = queue.pop().unwrap().out else {
            panic!("a frame");
        };
        joiner.read(&mut frame.as_slice()).unwrap()
    };
    assert_eq!(read(), pieces::Joined::Part);
    assert!(queue.withdraw(RequestId::new(i64::from(b'a'))));
    assert!(!queue.withdraw(RequestId::new(i64::from(b'a'))));
    assert_eq!(read(), pieces::Joined::Part);
    assert_eq!(read(), pieces::Joined::Message(vec![b'b']));
    assert_eq!(joiner.load(), (0, 0), "nothing of it is kept");
    assert_eq!(queue.load(), (0, 0));
}

#[test]
fn a_begun_large_answer_taken_back_leaves_every_count_at_zero() {
    let queue = Queue::default();
    queue.cut_at(1024);
    let id = RequestId::new(1);
    let bytes = framing::frame(&vec![b'x'; RESERVED_BYTES + 1]);
    let held = Held::own(bytes.len());
    (queue.push(Out::Frame(bytes), held, Place::control(), Some(id))).unwrap();
    queue.pop().unwrap();
    assert!(queue.withdraw(id));
    queue.pop().expect("the word that the rest does not come");
    let state = queue.lock();
    assert_eq!(
        (state.items.len(), state.bytes, state.reserved_bytes, state.large),
        (0, 0, 0, 0)
    );
}
