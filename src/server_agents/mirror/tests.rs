use ide_session::PathKind;
use ide_thread::{AgentMessage, EntryKind, Lane, Update};

use ide_session::Marked;

use super::*;

fn subscriber(n: u64) -> SubscriberId {
    serde_json::from_value(serde_json::json!(n)).unwrap_or_else(|_| panic!("a subscriber's number"))
}

fn state(takes_prompts: bool) -> SessionState {
    SessionState {
        kind: PathKind::Claude,
        ended: false,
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

fn opened(there: u64, first: Batch) -> Opened {
    Opened {
        there: subscriber(there),
        key: format!("feed-{there}"),
        copy: Copy::Plain((*first.thread).clone()),
        first,
    }
}

fn started() -> Mirror {
    let first = batch(thread_with("first"), vec![Change::Cleared], vec![Signal::Ready]);
    Mirror::prepared(opened(1, first), PathKind::Claude, (None, None), Some(state(true)))
}

fn next(again: bool, unknown: bool) -> Next {
    Next {
        again,
        unknown,
        gaps: Vec::new(),
        lost: false,
    }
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
    assert!(mirror.begin_read());
    assert!(!mirror.begin_read());
    assert!(!mirror.begin_read());
    assert_eq!(
        mirror.end_read(Read::default()),
        next(true, false),
        "one more for all that came"
    );
    assert!(mirror.begin_read());
    assert_eq!(mirror.end_read(Read::default()), next(false, false));
}

#[test]
fn what_a_tab_did_not_take_yet_adds_up_and_a_redraw_replaces_the_changes() {
    let mut mirror = started();
    mirror.take(subscriber(1));
    let read = |delta: Delta| Read {
        feeds: vec![(subscriber(1), Some(Taken::Plain(delta)))],
        ..Read::default()
    };
    let one = batch(thread_with("one"), vec![Change::Usage], vec![Signal::Capabilities]);
    mirror.begin_read();
    mirror.end_read(read(Delta::Whole(one)));
    let two = batch(thread_with("two"), vec![Change::Background], Vec::new());
    mirror.begin_read();
    mirror.end_read(read(Delta::Whole(two)));
    let waiting = mirror.take(subscriber(1)).unwrap();
    assert_eq!(waiting.changes, vec![Change::Usage, Change::Background]);
    assert_eq!(waiting.signals, vec![Signal::Capabilities]);
    let three = batch(thread_with("three"), vec![Change::Usage], Vec::new());
    let redraw = batch(thread_with("four"), vec![Change::Cleared], Vec::new());
    mirror.end_read(read(Delta::Whole(three)));
    mirror.end_read(read(Delta::Whole(redraw)));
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
    assert_eq!(mirror.end_read(read), next(false, true));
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

#[test]
fn a_session_joined_again_replaces_what_the_tab_had_with_a_whole_snapshot_under_its_new_subscriber() {
    let mut mirror = started();
    mirror.take(subscriber(1));
    mirror.link = Link::Reconnecting;
    let whole = batch(thread_with("again"), vec![Change::Cleared], vec![Signal::Ready]);
    mirror.rejoined(
        Rejoined {
            feeds: vec![(subscriber(1), opened(5, whole))],
            state: Some(state(true)),
            offer: None,
            settings: None,
        },
        false,
    );
    assert_eq!(mirror.link, Link::Here);
    assert_eq!(mirror.keys(), vec![(subscriber(1), "feed-5".to_string())]);
    assert_eq!(mirror.feeds(), vec![(subscriber(1), subscriber(5))]);
    let waiting = mirror.take(subscriber(1)).unwrap();
    assert!(waiting.is_redraw() && waiting.signals == vec![Signal::Ready]);
    assert_eq!(
        mirror.leave(subscriber(1)),
        Some(subscriber(5)),
        "ended there under its new number"
    );
    assert!(mirror.feeds().is_empty());
}

#[test]
fn only_news_of_the_offer_reads_it_again() {
    let quiet = Delta::Whole(batch(thread_with("a"), Vec::new(), vec![Signal::TurnStarted(turn())]));
    assert!(!learns(&Taken::Plain(quiet)));
    let ready = Delta::Whole(batch(thread_with("a"), Vec::new(), vec![Signal::Ready]));
    assert!(learns(&Taken::Plain(ready)));
}

fn turn() -> ide_session::TurnId {
    serde_json::from_value(serde_json::json!(1)).unwrap_or_else(|_| panic!("a turn's number"))
}

fn marked(thread: &Thread, changes: Vec<Change>, base: u64, revision: u64) -> Taken {
    let delta = match thread.patch(&changes) {
        Some(patch) => Delta::Patch {
            patch: Box::new(patch),
            changes,
            signals: vec![Signal::Capabilities],
        },
        None => Delta::Whole(batch(thread.clone(), changes, Vec::new())),
    };
    let mark = ide_session::FeedMark {
        generation: 1,
        base,
        revision,
        lost_signals: 0,
    };
    Taken::Marked(Box::new(Marked { delta, mark }))
}

#[test]
fn a_feed_that_missed_a_batch_keeps_its_signals_and_asks_for_the_whole_thread() {
    let first = thread_with("first");
    let mut copy = ide_session::Mirror::default();
    let whole = marked(&first, vec![Change::Cleared], 0, 1);
    let Taken::Marked(whole) = whole else {
        panic!("a marked batch");
    };
    let batch = copy.lay(*whole).unwrap_or_else(|_| panic!("a whole thread lays"));
    let opened = Opened {
        there: subscriber(1),
        key: "feed-1".into(),
        copy: Copy::Marked(copy),
        first: batch,
    };
    let mut mirror = Mirror::prepared(opened, PathKind::Claude, (None, None), Some(state(true)));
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
    mirror.begin_read();
    let skipped = Read {
        feeds: vec![(subscriber(1), Some(marked(&later, changes, 2, 3)))],
        ..Read::default()
    };
    let next = mirror.end_read(skipped);
    assert_eq!(next.gaps, vec![subscriber(1)], "revision 2 never came");
    let waiting = mirror.take(subscriber(1)).unwrap();
    assert_eq!(waiting.signals, vec![Signal::Capabilities], "what happened is not lost");
}

#[test]
fn a_feed_opened_for_another_tab_gets_its_snapshot_and_a_number_no_other_feed_holds() {
    let mut mirror = started();
    let joined = mirror.add_feed(opened(
        2,
        batch(thread_with("second"), vec![Change::Cleared], Vec::new()),
    ));
    assert_eq!(joined, subscriber(2));
    assert!(mirror.take(joined).is_some_and(|batch| batch.is_redraw()));
    let clash = mirror.add_feed(opened(
        1,
        batch(thread_with("third"), vec![Change::Cleared], Vec::new()),
    ));
    assert_ne!(clash, subscriber(1), "an earlier connection's feed holds that number");
    assert_ne!(clash, subscriber(2));
    assert_eq!(mirror.feeds().len(), 3);
}

#[test]
fn a_take_without_answer_or_a_feed_that_dropped_signals_asks_for_everything_again() {
    let mut mirror = started();
    mirror.take(subscriber(1));
    mirror.begin_read();
    let failed = Read {
        failed: vec![subscriber(1), subscriber(9)],
        ..Read::default()
    };
    assert_eq!(
        mirror.end_read(failed).gaps,
        vec![subscriber(1)],
        "the take may have drained the feed, so the whole thread comes next (F19)"
    );
    let Taken::Marked(mut whole) = marked(&thread_with("whole"), vec![Change::Cleared], 0, 4) else {
        panic!("marked takes are marked");
    };
    whole.mark.lost_signals = 3;
    mirror.begin_read();
    let lost = Read {
        feeds: vec![(subscriber(1), Some(Taken::Marked(whole)))],
        ..Read::default()
    };
    let next = mirror.end_read(lost);
    assert!(
        next.lost && next.gaps.is_empty(),
        "laid, but what the signals said is asked for (C23)"
    );
}
