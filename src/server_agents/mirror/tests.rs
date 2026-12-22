use ide_session::{Delta, PathKind, Signal};
use ide_thread::{AgentMessage, EntryKind, Lane, ThreadId, Update};

use super::*;

fn subscriber(n: u64) -> SubscriberId {
    serde_json::from_value(serde_json::json!(n)).unwrap_or_else(|_| panic!("a subscriber's number"))
}

fn state(takes_prompts: bool) -> SessionState {
    SessionState {
        kind: PathKind::Claude,
        ended: false,
        ready: true,
        takes_prompts,
        replay: false,
    }
}

fn thread_with(text: &str) -> Thread {
    let mut thread = Thread::new(ThreadId::from("t"), "claude", "/work");
    thread.apply(Update::Put {
        lane: Lane::Main,
        key: Some(text.into()),
        at: std::time::UNIX_EPOCH,
        entry: EntryKind::AgentMessage(AgentMessage {
            markdown: text.into(),
            streaming: false,
        }),
    });
    thread
}

fn batch(thread: Thread, changes: Vec<Change>, signals: Vec<Signal>) -> Batch {
    Batch {
        thread: Arc::new(thread),
        changes,
        signals,
    }
}

/// `delta` as the server sends it for revision `revision` after `base`.
fn marked(delta: Delta, base: u64, revision: u64) -> Box<Marked> {
    let mark = ide_session::FeedMark {
        generation: 1,
        base,
        revision,
        lost_signals: 0,
    };
    Box::new(Marked { delta, mark })
}

fn opened(there: u64, first: Batch) -> Opened {
    let mut copy = ide_session::Mirror::default();
    let first = (copy.lay(*marked(Delta::Whole(first), 0, 1))).unwrap_or_else(|_| panic!("a whole thread lays"));
    Opened {
        there: subscriber(there),
        key: format!("feed-{there}"),
        copy,
        first,
    }
}

/// What opening a feed of a session that takes prompts learned.
fn learned() -> crate::server_agents::Learned {
    ((None, None), state(true))
}

fn started() -> Mirror {
    let first = batch(thread_with("first"), vec![Change::Cleared], vec![Signal::Ready]);
    Mirror::prepared(opened(1, first), PathKind::Claude, learned())
}

fn next(follows: Follows, unknown: bool) -> Next {
    Next {
        unknown,
        lost: false,
        follows,
    }
}

/// The feeds the next read asks for, by the tab's subscriber, and whether each takes the whole thread.
fn asked(mirror: &mut Mirror) -> Vec<(SubscriberId, bool)> {
    let feeds = mirror.begin_read().expect("a read starts");
    feeds.into_iter().map(|feed| (feed.tab, feed.whole)).collect()
}

#[test]
fn the_tab_that_started_the_session_claims_its_subscription_and_snapshot_once() {
    let mut mirror = started();
    assert_eq!(mirror.claim(), Some((subscriber(1), PathKind::Claude)));
    assert_eq!(mirror.claim(), None);
    let first = mirror.take(subscriber(1)).unwrap();
    assert!(first.is_redraw() && first.signals == vec![Signal::Ready]);
    let next = mirror.take(subscriber(1)).unwrap();
    assert!(next.changes.is_empty() && next.signals.is_empty(), "nothing new waits");
    assert!(mirror.take(subscriber(9)).is_none(), "a feed not kept here");
}

#[test]
fn news_during_a_read_starts_one_more_read_after_it() {
    let mut mirror = started();
    assert!(mirror.begin_read().is_some());
    assert!(mirror.begin_read().is_none());
    assert!(mirror.begin_read().is_none());
    assert_eq!(
        mirror.end_read(Ok(Read::default()), true),
        next(Follows::Now, false),
        "one more for all that came"
    );
    assert!(mirror.begin_read().is_some());
    assert_eq!(
        mirror.end_read(Ok(Read::default()), true),
        next(Follows::Nothing, false)
    );
}

#[test]
fn what_a_tab_did_not_take_yet_adds_up_and_a_redraw_replaces_the_changes() {
    let mut mirror = started();
    mirror.take(subscriber(1));
    let read = |batch: Batch| Read {
        feeds: vec![(subscriber(1), Some(marked(Delta::Whole(batch), 0, 1)))],
        ..Read::default()
    };
    let one = batch(thread_with("one"), vec![Change::Usage], vec![Signal::Capabilities]);
    mirror.begin_read();
    mirror.end_read(Ok(read(one)), true);
    let two = batch(thread_with("two"), vec![Change::Background], Vec::new());
    mirror.begin_read();
    mirror.end_read(Ok(read(two)), true);
    let waiting = mirror.take(subscriber(1)).unwrap();
    assert_eq!(waiting.changes, vec![Change::Usage, Change::Background]);
    assert_eq!(waiting.signals, vec![Signal::Capabilities]);
    let three = batch(thread_with("three"), vec![Change::Usage], Vec::new());
    let redraw = batch(thread_with("four"), vec![Change::Cleared], Vec::new());
    mirror.end_read(Ok(read(three)), true);
    mirror.end_read(Ok(read(redraw)), true);
    assert!(mirror.take(subscriber(1)).unwrap().is_redraw());
    assert!(
        mirror
            .thread
            .as_ref()
            .is_some_and(|thread| thread.entries(&Lane::Main).len() == 1)
    );
}

#[test]
fn a_feed_the_server_no_longer_knows_asks_for_the_session_to_be_joined_again() {
    let mut mirror = started();
    mirror.begin_read();
    let read = Read {
        feeds: vec![(subscriber(1), None)],
        state: Some(state(false)),
        ..Read::default()
    };
    assert_eq!(mirror.end_read(Ok(read), true), next(Follows::Nothing, true));
    assert_eq!(mirror.state, Some(state(false)));
}

#[test]
fn a_session_out_of_reach_takes_no_prompts_and_one_gone_from_the_server_ended() {
    let mut mirror = started();
    assert!(mirror.flags().unwrap().takes_prompts);
    mirror.link = Link::Reconnecting;
    assert!(!mirror.flags().unwrap().takes_prompts, "prompts wait in the tab");
    mirror.missing();
    assert_eq!(mirror.link, Link::Missing);
    assert!(mirror.flags().unwrap().ended);
}

/// Each feed's subscriber as the tab knows it and the one in the server.
fn there(mirror: &Mirror) -> Vec<(SubscriberId, SubscriberId)> {
    mirror.feeds.iter().map(|feed| (feed.tab, feed.there)).collect()
}

#[test]
fn a_session_joined_again_replaces_what_the_tab_had_with_a_whole_snapshot_under_its_new_subscriber() {
    let mut mirror = started();
    mirror.take(subscriber(1));
    mirror.link = Link::Reconnecting;
    let whole = batch(thread_with("again"), vec![Change::Cleared], vec![Signal::Ready]);
    mirror.rejoined(Rejoined {
        feeds: vec![(subscriber(1), opened(5, whole))],
        state: state(true),
        offered: None,
    });
    assert_eq!(mirror.link, Link::Here);
    assert_eq!(there(&mirror), vec![(subscriber(1), subscriber(5))]);
    let waiting = mirror.take(subscriber(1)).unwrap();
    assert!(waiting.is_redraw() && waiting.signals == vec![Signal::Ready]);
    let before = mirror.begin_rejoin().expect("none runs");
    assert_eq!(before.keys, vec![(subscriber(1), "feed-5".to_string())]);
    assert!(mirror.begin_rejoin().is_none(), "one at a time (E456)");
    assert_eq!(
        mirror.leave(subscriber(1)),
        Some((subscriber(5), 1)),
        "ended there under its new number"
    );
    assert!(there(&mirror).is_empty());
}

/// What `changes` made of `thread`, and that the agent's offer changed.
fn patch(thread: &Thread, changes: Vec<Change>, base: u64, revision: u64) -> Box<Marked> {
    let Some(patch) = thread.patch(&changes) else {
        panic!("changes that fit a patch");
    };
    let delta = Delta::Patch {
        patch: Box::new(patch),
        changes,
        signals: vec![Signal::Capabilities],
    };
    marked(delta, base, revision)
}

#[test]
fn a_feed_that_missed_a_batch_keeps_its_signals_and_asks_for_the_whole_thread() {
    let first = thread_with("first");
    let opened = opened(1, batch(first.clone(), vec![Change::Cleared], Vec::new()));
    let mut mirror = Mirror::prepared(opened, PathKind::Claude, learned());
    mirror.take(subscriber(1));
    let mut later = first.clone();
    let changes = later.apply(Update::Put {
        lane: Lane::Main,
        key: Some("later".into()),
        at: std::time::UNIX_EPOCH,
        entry: EntryKind::AgentMessage(AgentMessage {
            markdown: "later".into(),
            streaming: false,
        }),
    });
    let feeds = mirror.begin_read().expect("a read starts");
    assert_eq!(
        feeds[0].generation, 1,
        "a number is named with the generation it comes from (E473)"
    );
    let skipped = Read {
        feeds: vec![(subscriber(1), Some(patch(&later, changes.clone(), 2, 3)))],
        ..Read::default()
    };
    assert_eq!(
        mirror.end_read(Ok(skipped), true),
        next(Follows::Now, false),
        "revision 2 never came"
    );
    assert_eq!(asked(&mut mirror), vec![(subscriber(1), true)]);
    let again = Read {
        feeds: vec![(subscriber(1), Some(patch(&later, changes, 4, 5)))],
        ..Read::default()
    };
    assert!(
        matches!(mirror.end_read(Ok(again), true).follows, Follows::Later(..)),
        "a gap the whole thread leaves as well is not read at once again and again (E471)"
    );
    let waiting = mirror.take(subscriber(1)).unwrap();
    assert_eq!(
        waiting.signals,
        vec![Signal::Capabilities, Signal::Capabilities],
        "what happened is not lost"
    );
}

#[test]
fn a_feed_opened_for_another_tab_gets_its_snapshot_and_a_number_no_other_feed_holds() {
    let mut mirror = started();
    let second = batch(thread_with("second"), vec![Change::Cleared], Vec::new());
    let joined = mirror.add_feed(opened(2, second), learned());
    assert_eq!(joined, subscriber(2));
    assert!(mirror.take(joined).is_some_and(|batch| batch.is_redraw()));
    let third = batch(thread_with("third"), vec![Change::Cleared], Vec::new());
    let clash = mirror.add_feed(opened(1, third), learned());
    assert_ne!(clash, subscriber(1), "an earlier connection's feed holds that number");
    assert_ne!(clash, subscriber(2));
    assert_eq!(there(&mirror).len(), 3);
}

#[test]
fn a_take_without_answer_or_a_feed_that_dropped_signals_asks_for_everything_again() {
    let mut mirror = started();
    mirror.take(subscriber(1));
    assert_eq!(asked(&mut mirror), vec![(subscriber(1), false)]);
    let failed = Read {
        failed: vec![subscriber(1), subscriber(9)],
        ..Read::default()
    };
    let Follows::Later(_, round) = mirror.end_read(Ok(failed), true).follows else {
        panic!("another read after a pause (E471)");
    };
    assert!(mirror.begin_read().is_none(), "news waits for the pause");
    assert!(mirror.read_due(round));
    assert_eq!(
        asked(&mut mirror),
        vec![(subscriber(1), true)],
        "the take may have drained the feed, so the whole thread comes next (F19)"
    );
    let whole = batch(thread_with("whole"), vec![Change::Cleared], Vec::new());
    let mut whole = marked(Delta::Whole(whole), 0, 4);
    whole.mark.lost_signals = 3;
    let lost = Read {
        feeds: vec![(subscriber(1), Some(whole))],
        ..Read::default()
    };
    let next = mirror.end_read(Ok(lost), true);
    assert!(
        next.lost && next.follows == Follows::Nothing,
        "laid, but what the signals said is asked for (C23)"
    );
}

#[test]
fn an_answer_the_app_cannot_read_ends_the_reads_until_the_session_is_joined_again_with_whole_threads() {
    let mut mirror = started();
    assert!(mirror.begin_read().is_some());
    assert!(mirror.begin_read().is_none(), "news while it runs");
    assert_eq!(
        mirror.end_read(Err(Unreached::Mismatch), true),
        next(Follows::Nothing, false)
    );
    for _ in 0..3 {
        assert!(mirror.begin_read().is_none(), "news reads nothing (E471)");
    }
    mirror.begin_rejoin().expect("none runs");
    assert_eq!(mirror.not_rejoined(Unreached::Mismatch, true), Follows::Nothing);
    assert!(
        mirror.begin_read().is_none(),
        "nor after a rejoin that could not be read either"
    );
    mirror.begin_rejoin().expect("none runs");
    let whole = batch(thread_with("again"), vec![Change::Cleared], Vec::new());
    let rejoined = Rejoined {
        feeds: vec![(subscriber(1), opened(5, whole))],
        state: state(true),
        offered: None,
    };
    mirror.rejoined(rejoined);
    assert_eq!(
        asked(&mut mirror),
        vec![(subscriber(1), false)],
        "its snapshot was whole"
    );
}

#[test]
fn a_pause_before_a_read_ends_in_nothing_once_a_rejoin_is_due_and_a_read_not_sent_waits_for_the_connection() {
    let mut mirror = started();
    mirror.begin_read();
    let Follows::Later(_, round) = mirror.end_read(Err(Unreached::Unanswered), true).follows else {
        panic!("another read after a pause");
    };
    mirror.link = Link::Reconnecting;
    assert!(!mirror.read_due(round), "the rejoin brings whole snapshots");
    mirror.link = Link::Here;
    assert!(mirror.read_due(round));
    mirror.begin_read();
    assert_eq!(
        mirror.end_read(Err(Unreached::Unreachable), false),
        next(Follows::Nothing, false)
    );
}
