use std::io::Read;
use std::sync::mpsc;
use std::time::Duration;

use super::*;
use crate::terminals::Relay;
use crate::terminals::stream::send_out;

const MIB: usize = 1 << 20;

fn view(account: &Arc<Account>) -> (Arc<View>, UnixStream) {
    let (server, client) = UnixStream::pair().unwrap();
    (View::new(account, server, false), client)
}

fn chunk(bytes: usize) -> Chunk {
    Arc::from(vec![b'x'; bytes])
}

#[test]
fn a_view_too_far_behind_by_bytes_is_let_go_and_its_client_sees_the_end() {
    let account = Arc::new(Account::default());
    let (slow, mut client) = view(&account);
    let mut offered = 0;
    while slow.offer(&chunk(MIB)) {
        offered += 1;
        assert!(slow.waiting() <= VIEW_BYTES);
        assert!(offered <= VIEW_BYTES / MIB, "the view was never let go");
    }
    assert_eq!(offered, VIEW_BYTES / MIB);
    assert_eq!(
        (slow.waiting(), account.bytes()),
        (0, 0),
        "its output is dropped at once"
    );
    assert!(slow.next().is_none());
    let mut rest = Vec::new();
    assert_eq!(client.read_to_end(&mut rest).unwrap(), 0, "its connection ends");
}

#[test]
fn a_view_too_far_behind_by_chunks_is_let_go() {
    let account = Arc::new(Account::default());
    let (slow, _client) = view(&account);
    for _ in 0..VIEW_CHUNKS {
        assert!(slow.offer(&chunk(1)));
    }
    assert!(!slow.offer(&chunk(1)));
    assert_eq!(account.bytes(), 0);
}

#[test]
fn one_larger_chunk_is_taken_while_nothing_else_waits() {
    let account = Arc::new(Account::default());
    let (view, _client) = view(&account);
    assert!(
        view.offer(&chunk(VIEW_BYTES + 1)),
        "a long history still reaches a new view"
    );
    assert!(!view.offer(&chunk(1)));
}

#[test]
fn a_chunk_waiting_for_several_views_of_a_terminal_counts_once() {
    let account = Arc::new(Account::default());
    let mut relay = Relay::new(&account);
    let views: Vec<(Arc<View>, UnixStream)> = (0..3).map(|_| view(&account)).collect();
    for (id, (view, _)) in (0..).zip(&views) {
        relay.join(id, Arc::clone(view));
    }
    relay.hear(&vec![b'x'; MIB]);
    assert_eq!(account.bytes(), MIB);
    assert!(views.iter().all(|(view, _)| view.waiting() == MIB));
    let mut taken = 0;
    for (view, _) in &views {
        assert!(view.next().is_some());
        taken += 1;
        let expected = if taken < views.len() { MIB } else { 0 };
        assert_eq!(account.bytes(), expected, "held while a view still waits for it");
    }
}

#[test]
fn past_the_bound_for_all_views_the_one_furthest_behind_is_let_go() {
    let account = Arc::new(Account::default());
    let mut terminals: Vec<(Relay, Arc<View>, UnixStream)> = (0..5)
        .map(|id| {
            let mut relay = Relay::new(&account);
            let (view, client) = view(&account);
            relay.join(id, Arc::clone(&view));
            (relay, view, client)
        })
        .collect();
    let behind = VIEW_BYTES - MIB;
    let Some((last, busy)) = terminals.split_last_mut() else {
        panic!("five terminals");
    };
    for (relay, _, _) in busy.iter_mut() {
        for _ in 0..behind / MIB {
            relay.hear(&vec![b'x'; MIB]);
        }
    }
    assert_eq!(account.bytes(), 4 * behind);
    for _ in 0..5 {
        last.0.hear(&vec![b'y'; MIB]);
        assert!(account.bytes() <= ALL_BYTES, "{} bytes wait", account.bytes());
    }
    assert_eq!(last.1.waiting(), 5 * MIB, "the view only a little behind stays");
    let let_go = terminals.iter().filter(|(_, view, _)| view.waiting() == 0).count();
    assert_eq!(let_go, 1, "only as many views go as the bound needs");
}

#[test]
fn a_terminal_that_ends_under_a_full_queue_still_sends_what_waits() {
    let account = Arc::new(Account::default());
    let mut relay = Relay::new(&account);
    let (view, _client) = view(&account);
    relay.join(1, Arc::clone(&view));
    for _ in 0..VIEW_BYTES / MIB {
        relay.hear(&vec![b'x'; MIB]);
    }
    assert_eq!(view.waiting(), VIEW_BYTES, "the view's queue is full");
    relay.end();
    let mut sent = 0;
    while let Some(chunk) = view.next() {
        sent += chunk.len();
    }
    assert_eq!(sent, VIEW_BYTES, "all of it goes out, then the connection ends");
    assert_eq!(account.bytes(), 0);
    let (late, _client) = self::view(&account);
    relay.join(2, Arc::clone(&late));
    assert!(late.next().is_none(), "a view attaching after the end goes at once");
}

#[test]
fn a_client_that_leaves_frees_its_waiting_output_at_once() {
    let account = Arc::new(Account::default());
    let mut relay = Relay::new(&account);
    let (view, _client) = view(&account);
    relay.join(7, Arc::clone(&view));
    relay.hear(&vec![b'x'; MIB]);
    let gone = relay.leave(7).unwrap();
    gone.let_go();
    assert!(relay.views.is_empty());
    assert_eq!(account.bytes(), 0);
    assert!(view.next().is_none());
}

#[test]
fn letting_go_ends_a_writer_blocked_on_a_client_that_does_not_read() {
    let account = Arc::new(Account::default());
    let (server, client) = UnixStream::pair().unwrap();
    let view = View::new(&account, server.try_clone().unwrap(), false);
    let (done, finished) = mpsc::channel();
    let writer = Arc::clone(&view);
    std::thread::spawn(move || {
        send_out(&writer, server);
        let _ = done.send(());
    });
    for _ in 0..8 {
        assert!(view.offer(&chunk(MIB)));
    }
    assert!(
        finished.recv_timeout(Duration::from_millis(200)).is_err(),
        "the writer waits on the client"
    );
    view.let_go();
    finished.recv_timeout(Duration::from_secs(5)).expect("the writer ends");
    assert_eq!(account.bytes(), 0);
    drop(client);
}

#[test]
fn a_panic_halfway_through_a_change_leaves_byte_counts_that_match_what_waits() {
    let account = Arc::new(Account::default());
    let (watching, _client) = view(&account);
    assert!(watching.offer(&chunk(3)));
    assert!(watching.offer(&chunk(4)));
    let held = Arc::clone(&watching);
    let _ = std::thread::spawn(move || {
        held.waiting.lock().unwrap().bytes = VIEW_BYTES;
        held.account.ledger.lock().unwrap().bytes = 0;
        let _both = (held.waiting.lock().unwrap(), held.account.ledger.lock().unwrap());
        panic!("halfway");
    })
    .join();
    assert_eq!((watching.waiting(), account.bytes()), (7, 7));
    assert!(!watching.waiting.is_poisoned() && !account.ledger.is_poisoned());
}
