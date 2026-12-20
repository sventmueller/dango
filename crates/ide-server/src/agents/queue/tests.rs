use std::sync::mpsc;

use ide_wire::refusal::{BUSY, NOT_RUN, UNCLEAR};

use super::*;

fn answer() -> (Pending, mpsc::Receiver<Reply>) {
    let (tell, heard) = mpsc::channel();
    let pending = Pending::new(Box::new(move |reply| {
        let _ = tell.send(reply);
    }));
    (pending, heard)
}

/// The code of the refusal `reply`.
fn code(reply: Reply) -> String {
    match reply {
        Reply::Refused(why) => why.code,
        other => panic!("not refused: {other:?}"),
    }
}

fn request(kind: Kind) -> (Queued, mpsc::Receiver<Reply>) {
    let (pending, heard) = answer();
    (Queued::answered(kind, pending, |_, _| {}), heard)
}

fn internal() -> Queued {
    Queued::plain(Kind::Internal, Box::new(|_| {}))
}

#[test]
fn a_pending_answer_says_whether_its_request_ran() {
    let (pending, heard) = answer();
    drop(pending);
    assert_eq!(code(heard.recv().unwrap()), NOT_RUN);

    let (pending, heard) = answer();
    drop(pending.begin());
    assert_eq!(code(heard.recv().unwrap()), UNCLEAR);

    let (pending, heard) = answer();
    pending.begin().send(Reply::Done);
    assert_eq!(heard.recv().unwrap(), Reply::Done);
    assert!(heard.recv().is_err(), "a request is answered once");
}

#[test]
fn requests_are_bounded_by_count_and_stopping_keeps_its_room() {
    let queue = Queue::default();
    let mut waiting = Vec::new();
    for _ in 0..REQUESTS {
        let (job, heard) = request(Kind::Request(1));
        assert!(queue.push(job).is_ok());
        waiting.push(heard);
    }
    let (job, _) = request(Kind::Request(1));
    let (job, why) = queue.push(job).expect_err("a full queue takes no request");
    assert_eq!(why, BUSY);
    job.refuse(why);

    for _ in 0..RESERVED {
        let (job, _) = request(Kind::Control);
        assert!(queue.push(job).is_ok(), "stopping and ending find room");
    }
    let (job, _) = request(Kind::Control);
    assert_eq!(queue.push(job).err().map(|(_, why)| why), Some(BUSY));
    assert!(queue.push(internal()).is_ok(), "the server's own work is always taken");
    assert_eq!(queue.load(), (REQUESTS + RESERVED, REQUESTS));

    queue.pop().unwrap();
    assert_eq!(queue.load(), (REQUESTS + RESERVED - 1, REQUESTS - 1));
    let (job, _) = request(Kind::Request(1));
    assert_eq!(
        queue.push(job).err().map(|(_, why)| why),
        Some(BUSY),
        "the reserved room is not a request's"
    );
}

#[test]
fn requests_are_bounded_by_the_bytes_they_hold() {
    let queue = Queue::default();
    let (big, _) = request(Kind::Request(BYTES * 2));
    assert!(queue.push(big).is_ok(), "an empty queue takes one larger request");
    let (small, _) = request(Kind::Request(1));
    assert_eq!(queue.push(small).err().map(|(_, why)| why), Some(BUSY));
    queue.pop().unwrap();
    assert_eq!(queue.load(), (0, 0));

    let (half, _) = request(Kind::Request(BYTES / 2));
    let (other, _) = request(Kind::Request(BYTES / 2));
    let (one_more, _) = request(Kind::Request(1));
    assert!(queue.push(half).is_ok() && queue.push(other).is_ok());
    assert_eq!(queue.push(one_more).err().map(|(_, why)| why), Some(BUSY));
    assert_eq!(queue.load(), (2, BYTES));
    let (stop, _) = request(Kind::Control);
    assert!(queue.push(stop).is_ok(), "stopping holds no payload");
}

#[test]
fn jobs_leave_in_the_order_they_were_taken() {
    let queue = Queue::default();
    let kinds = [Kind::Request(3), Kind::Internal, Kind::Control, Kind::Request(0)];
    for kind in kinds {
        let (job, _) = request(kind);
        queue.push(job).ok().unwrap();
    }
    let left: Vec<Kind> = kinds.iter().map(|_| queue.pop().unwrap().kind).collect();
    assert_eq!(left, kinds);
    assert_eq!(queue.load(), (0, 0));
}

#[test]
fn a_closed_queue_hands_back_what_waits_and_takes_nothing() {
    let queue = Queue::default();
    let (job, heard) = request(Kind::Request(5));
    queue.push(job).ok().unwrap();
    let left = queue.close();
    assert_eq!(left.len(), 1);
    assert!(queue.is_closed());
    assert!(queue.pop().is_none());
    assert_eq!(queue.load(), (0, 0));
    for job in left {
        job.refuse(NOT_RUN);
    }
    assert_eq!(code(heard.recv().unwrap()), NOT_RUN);

    let (job, heard) = request(Kind::Control);
    let (job, why) = queue.push(job).err().unwrap();
    job.refuse(why);
    assert_eq!(code(heard.recv().unwrap()), NOT_RUN);
}

#[test]
fn the_servers_own_work_does_not_keep_a_queue_alive() {
    let queue = Arc::new(Queue::default());
    let poster = Poster::of(&queue);
    poster.send(Box::new(|_| {}));
    assert!(queue.pop().is_some());
    drop(queue);
    poster.send(Box::new(|_| {}));
}

#[test]
fn a_panic_halfway_through_a_change_leaves_counts_that_match_the_jobs() {
    let queue = Arc::new(Queue::default());
    let (job, _) = request(Kind::Request(7));
    assert!(queue.push(job).is_ok());
    let (job, _) = request(Kind::Control);
    assert!(queue.push(job).is_ok());
    assert!(queue.push(internal()).is_ok());
    let held = Arc::clone(&queue);
    let _ = std::thread::spawn(move || {
        let mut state = held.state.lock().unwrap();
        state.requests = REQUESTS;
        state.held = BYTES;
        panic!("halfway");
    })
    .join();
    assert_eq!(queue.load(), (2, 7));
    assert!(!queue.state.is_poisoned());
}
