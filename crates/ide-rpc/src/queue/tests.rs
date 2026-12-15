use super::*;

fn frame(bytes: usize) -> (Out, Held) {
    (Out::Frame(vec![b'x'; bytes]), Held::own(bytes))
}

fn push(queue: &Queue, bytes: usize, room: Room) -> Result<(), SendError> {
    let (out, held) = frame(bytes);
    queue.push(out, held, room)
}

fn built(queue: &Queue, held: Held) -> Result<(), SendError> {
    queue.push(Out::Built(Box::new(|| None)), held, Room::Regular)
}

#[test]
fn messages_are_bounded_by_count_and_cancelling_keeps_its_room() {
    let queue = Queue::default();
    for _ in 0..FRAMES {
        push(&queue, 1, Room::Regular).unwrap();
    }
    assert_eq!(push(&queue, 1, Room::Regular), Err(SendError::Congested));
    for _ in 0..RESERVED {
        push(&queue, 60, Room::Reserved).expect("cancelling and answering find room");
    }
    assert_eq!(push(&queue, 60, Room::Reserved), Err(SendError::Congested));
    assert_eq!(queue.load(), (FRAMES + RESERVED, FRAMES + RESERVED * 60));
    queue.pop().unwrap();
    assert_eq!(
        push(&queue, 1, Room::Regular),
        Err(SendError::Congested),
        "the reserved room is not an ordinary message's"
    );
}

#[test]
fn messages_are_bounded_by_the_bytes_they_hold_and_cancelling_still_fits() {
    let queue = Queue::default();
    let part = BYTES / 4;
    for _ in 0..4 {
        push(&queue, part, Room::Regular).unwrap();
    }
    assert_eq!(push(&queue, 1, Room::Regular), Err(SendError::Congested));
    assert_eq!(
        built(&queue, Held::own(1)),
        Err(SendError::Congested),
        "a lazily built message counts too"
    );
    push(&queue, 60, Room::Reserved).expect("a cancel fits beside a queue full of bytes");
    assert_eq!(queue.load(), (5, BYTES + 60));
    queue.pop().unwrap();
    assert_eq!(
        push(&queue, part, Room::Regular),
        Err(SendError::Congested),
        "the cancel's bytes count"
    );
    push(&queue, part - 60, Room::Regular).unwrap();
    assert_eq!(queue.load(), (5, BYTES));
}

#[test]
fn one_larger_message_is_taken_into_an_empty_queue_and_cancelling_still_fits() {
    let queue = Queue::default();
    push(&queue, BYTES * 2, Room::Regular).expect("one large document still goes");
    assert_eq!(push(&queue, 1, Room::Regular), Err(SendError::Congested));
    push(&queue, 60, Room::Reserved).expect("a cancel fits behind it");
    push(&queue, 60, Room::Reserved).expect("and another within the reserved bytes");
    assert_eq!(
        push(&queue, RESERVED_BYTES, Room::Reserved),
        Err(SendError::Congested),
        "the reserved bytes are bounded too"
    );
}

#[test]
fn a_lazily_built_message_counts_what_its_caller_says_until_the_writer_takes_it() {
    let queue = Queue::default();
    built(&queue, Held::own(BYTES - 10)).unwrap();
    assert_eq!(queue.load(), (1, BYTES - 10));
    assert_eq!(push(&queue, 11, Room::Regular), Err(SendError::Congested));
    push(&queue, 10, Room::Regular).unwrap();
    assert!(matches!(queue.pop(), Some(Out::Built(_))));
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
    push(&queue, 5, Room::Regular).unwrap();
    queue.end();
    assert_eq!(push(&queue, 5, Room::Reserved), Err(SendError::Closed));
    assert!(queue.pop().is_some());
    assert!(queue.pop().is_none());

    let queue = Queue::default();
    push(&queue, 5, Room::Regular).unwrap();
    built(&queue, Held::shared(1, 9)).unwrap();
    push(&queue, 5, Room::Reserved).unwrap();
    queue.abandon();
    assert_eq!(queue.load(), (0, 0));
    assert!(queue.pop().is_none());
    assert_eq!(push(&queue, 5, Room::Regular), Err(SendError::Closed));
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
    push(&queue, 5, Room::Regular).unwrap();
    push(&queue, 5, Room::Reserved).unwrap();
    queue.end();
    assert_eq!(writer.join().unwrap(), 2);
}

#[test]
fn a_panic_halfway_through_a_change_leaves_counts_that_match_what_waits() {
    let queue = Arc::new(Queue::default());
    push(&queue, 10, Room::Regular).unwrap();
    let data: Arc<[u8]> = Arc::from(vec![0; 40]);
    built(&queue, Held::of_arc(&data, 40)).unwrap();
    built(&queue, Held::of_arc(&data, 40)).unwrap();
    push(&queue, 5, Room::Reserved).unwrap();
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
