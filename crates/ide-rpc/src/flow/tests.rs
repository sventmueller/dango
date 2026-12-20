use super::*;

const TIMEOUT: Duration = Duration::from_secs(5);

fn after(start: Instant, millis: u64) -> Instant {
    start + Duration::from_millis(millis)
}

#[test]
fn silence_expires_a_call_at_its_deadline_and_not_before() {
    let (start, moving) = (Instant::now(), Moving::default());
    let wait = moving.wait(start, TIMEOUT);
    assert_eq!(moving.left(&wait, after(start, 4000)), Some(Duration::from_secs(1)));
    assert_eq!(moving.left(&wait, after(start, 5000)), None);
}

#[test]
fn an_answer_that_keeps_arriving_outlasts_the_deadline_and_the_silence_after_it_counts_again() {
    let (start, mut moving) = (Instant::now(), Moving::default());
    let wait = moving.wait(start, TIMEOUT);
    for second in 1..60 {
        moving.moved(after(start, second * 1000), 16 * 1024);
        assert!(
            moving.left(&wait, after(start, second * 1000 + 999)).is_some(),
            "{second}"
        );
    }
    moving.end();
    let left = moving.left(&wait, after(start, 59_000));
    assert_eq!(
        left,
        Some(Duration::from_secs(4)),
        "only the second before the first byte counted"
    );
    assert_eq!(moving.left(&wait, after(start, 63_000)), None);
}

#[test]
fn an_answer_that_stops_halfway_expires_once_nothing_came_for_the_deadline() {
    let (start, mut moving) = (Instant::now(), Moving::default());
    let wait = moving.wait(start, TIMEOUT);
    moving.moved(after(start, 4900), 64 * 1024);
    assert!(moving.left(&wait, after(start, 9800)).is_some());
    assert_eq!(moving.left(&wait, after(start, 9900)), None);
}

#[test]
fn a_peer_that_drips_does_not_hold_a_call() {
    let (start, mut moving) = (Instant::now(), Moving::default());
    let wait = moving.wait(start, TIMEOUT);
    for second in 1..30 {
        moving.moved(after(start, second * 1000), 1);
    }
    assert_eq!(moving.left(&wait, after(start, 29_100)), None);
}

#[test]
fn small_frames_of_a_chatty_peer_leave_the_deadline_of_a_silent_call_where_it_is() {
    let (start, mut moving) = (Instant::now(), Moving::default());
    let wait = moving.wait(start, TIMEOUT);
    for tick in 1..50 {
        moving.moved(after(start, tick * 100), 300);
        moving.end();
    }
    assert_eq!(moving.left(&wait, after(start, 5000)), None);
}

#[test]
fn a_wait_that_begins_within_a_frame_counts_only_what_moves_from_then_on() {
    let (start, mut moving) = (Instant::now(), Moving::default());
    moving.begin(start, 1 << 20);
    moving.moved(after(start, 3000), 1 << 20);
    let wait = moving.wait(after(start, 3000), TIMEOUT);
    moving.end();
    assert_eq!(moving.left(&wait, after(start, 7000)), Some(Duration::from_secs(1)));
    assert_eq!(moving.left(&wait, after(start, 8000)), None);
}

#[test]
fn whole_pieces_of_an_unfinished_message_count_with_the_time_between_them() {
    let (start, mut moving) = (Instant::now(), Moving::default());
    let wait = moving.wait(start, TIMEOUT);
    for tick in 1..600 {
        moving.moved(after(start, tick * 100), 8 * 1024);
        moving.end_piece(true);
        assert!(moving.left(&wait, after(start, tick * 100 + 99)).is_some(), "{tick}");
    }
    assert!(moving.left(&wait, after(start, 64_700)).is_some());
    assert_eq!(
        moving.left(&wait, after(start, 64_900)),
        None,
        "its next piece did not come"
    );
    moving.moved(after(start, 64_950), 8 * 1024);
    moving.end_piece(false);
    let wait = moving.wait(after(start, 64_950), TIMEOUT);
    assert_eq!(moving.left(&wait, after(start, 69_950)), None, "nothing lasts of it");
}

#[test]
fn small_news_between_the_pieces_hold_no_call_once_the_pieces_stop() {
    let (start, mut moving) = (Instant::now(), Moving::default());
    let wait = moving.wait(start, TIMEOUT);
    moving.moved(start, 256 * 1024);
    moving.end_piece(true);
    for tick in 1..50 {
        moving.moved(after(start, tick * 100), 300);
        moving.end();
    }
    assert_eq!(moving.left(&wait, after(start, 5000)), None);
}

#[test]
fn pieces_that_drip_do_not_hold_a_call() {
    let (start, mut moving) = (Instant::now(), Moving::default());
    let wait = moving.wait(start, TIMEOUT);
    for second in 1..30 {
        moving.moved(after(start, second * 1000), 1);
        moving.end_piece(true);
    }
    assert_eq!(moving.left(&wait, after(start, 29_100)), None);
}
