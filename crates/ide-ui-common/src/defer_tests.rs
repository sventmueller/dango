use super::*;

fn queue() -> Queue<Key, &'static str> {
    Queue::default()
}

fn drain(queue: &mut Queue<Key, &'static str>, now: Instant) -> Vec<&'static str> {
    std::iter::from_fn(|| queue.pop(now)).collect()
}

#[test]
fn a_later_update_of_a_key_replaces_the_waiting_one_in_its_place() {
    let now = Instant::now();
    let mut queue = queue();
    assert!(
        queue.put(Key::Terminal(1), "terminal old", now),
        "the first update asks for a turn"
    );
    assert!(
        !queue.put(Key::Session(7), "session", now),
        "a turn is asked for already"
    );
    assert!(!queue.put(Key::Terminal(1), "terminal new", now));
    assert_eq!(queue.len(), 2);
    assert_eq!(queue.turn(false), Turn::Run);
    assert_eq!(drain(&mut queue, now), ["terminal new", "session"]);
    assert_eq!(queue.stats().replaced, 1);
    assert_eq!(queue.stats().run, 2);
    assert!(!queue.end(), "nothing is left");
}

#[test]
fn diagnostics_of_two_documents_never_replace_each_other() {
    let now = Instant::now();
    let mut queue = queue();
    let of = |uri: &str| Key::Diagnostics {
        folder: PathBuf::from("/p"),
        slot: 1,
        uri: uri.into(),
    };
    queue.put(of("file:///a.rs"), "a", now);
    queue.put(of("file:///b.rs"), "b", now);
    queue.put(of("file:///a.rs"), "a again", now);
    queue.turn(false);
    assert_eq!(drain(&mut queue, now), ["a again", "b"]);
}

#[test]
fn input_goes_first_but_never_starves_the_updates() {
    let now = Instant::now();
    let mut queue = queue();
    queue.put(Key::Session(1), "stream", now);
    let mut turns = Vec::new();
    for _ in 0..=YIELDS {
        turns.push(queue.turn(true));
    }
    assert_eq!(
        turns.last(),
        Some(&Turn::Run),
        "after {YIELDS} yields the updates run under input"
    );
    assert!(turns[..turns.len() - 1].iter().all(|turn| *turn == Turn::Wait));
    let later = now + Duration::from_millis(40);
    assert_eq!(drain(&mut queue, later), ["stream"]);
    assert_eq!(queue.stats().yielded, u64::from(YIELDS));
    assert_eq!(queue.stats().longest, Duration::from_millis(40));
    queue.put(Key::Session(1), "next", later);
    assert_eq!(queue.turn(true), Turn::Wait, "a run resets the count of yields");
}

#[test]
fn a_yielding_turn_asks_for_the_next_and_an_update_meanwhile_asks_for_none() {
    let now = Instant::now();
    let mut queue = queue();
    assert!(queue.put(Key::Terminal(2), "screen", now));
    assert_eq!(queue.turn(true), Turn::Wait);
    assert!(
        !queue.put(Key::Terminal(3), "other", now),
        "the turn after the frame is asked for"
    );
    assert_eq!(queue.turn(false), Turn::Run);
    assert_eq!(drain(&mut queue, now), ["screen", "other"]);
}

#[test]
fn what_a_turn_leaves_over_its_budget_comes_first_in_the_next() {
    let now = Instant::now();
    let mut queue = queue();
    queue.put(Key::Terminal(1), "first", now);
    queue.put(Key::Terminal(2), "second", now);
    queue.turn(false);
    assert_eq!(queue.pop(now), Some("first"));
    queue.put(Key::Terminal(3), "third", now);
    assert!(
        !queue.end(),
        "the update put during the turn asked for the next already"
    );
    queue.turn(false);
    assert_eq!(drain(&mut queue, now), ["second", "third"]);
}

#[test]
fn a_turn_left_with_updates_and_none_asked_asks_for_one() {
    let now = Instant::now();
    let mut queue = queue();
    queue.put(Key::Terminal(1), "first", now);
    queue.put(Key::Terminal(2), "second", now);
    queue.turn(false);
    assert_eq!(queue.pop(now), Some("first"));
    assert!(queue.end(), "the budget ran out with one left");
    assert!(!queue.end(), "asked once");
}

#[test]
fn an_update_put_after_its_key_ran_asks_for_a_turn_of_its_own() {
    let now = Instant::now();
    let mut queue = queue();
    queue.put(Key::Session(1), "one", now);
    queue.turn(false);
    assert_eq!(queue.pop(now), Some("one"));
    assert!(
        queue.put(Key::Session(1), "two", now),
        "its key no longer waits, so it needs a turn"
    );
    assert!(!queue.end(), "the turn it asked for comes");
    queue.turn(false);
    assert_eq!(queue.pop(now), Some("two"));
}
