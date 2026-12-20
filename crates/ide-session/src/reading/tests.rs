use std::sync::Arc;
use std::time::SystemTime;

use ide_thread::{AgentMessage, Change, EntryKind, Lane, Thread, ThreadId, Update};

use super::*;
use crate::feed::Feeds;
use crate::{
    AgentPath, Batch, Command, Delta, Launch, Mirror, Registry, Reply, Script, SessionId, Signal, UserChoices,
    UserRule, Wake,
};

/// A reply or command as it arrives in the other process.
fn sent<T: Serialize + serde::de::DeserializeOwned>(value: &T) -> T {
    serde_json::from_str(&serde_json::to_string(value).unwrap()).unwrap()
}

/// A session's feeds with its thread, as the driver holds them.
struct Server {
    thread: Arc<Thread>,
    feeds: Feeds,
}

impl Server {
    fn new() -> Server {
        let mut server = Server {
            thread: Arc::new(Thread::new(ThreadId::from("t"), "claude", "/w")),
            feeds: Feeds::new(7),
        };
        server.put("a1", "é");
        server
    }

    fn update(&mut self, update: Update, signals: &[Signal]) {
        let changes = Arc::make_mut(&mut self.thread).apply(update);
        self.feeds.publish(&changes, signals);
    }

    fn put(&mut self, key: &str, text: &str) {
        let update = Update::Put {
            lane: Lane::Main,
            key: Some(key.into()),
            at: SystemTime::UNIX_EPOCH,
            entry: EntryKind::AgentMessage(AgentMessage {
                markdown: text.into(),
                streaming: true,
            }),
        };
        self.update(update, &[]);
    }

    fn say(&mut self, text: &str) {
        let update = Update::Append {
            key: "a1".into(),
            text: text.into(),
        };
        self.update(update, &[]);
    }

    fn take(&mut self, id: SubscriberId, whole: bool) -> Marked {
        sent(&self.feeds.take_grown(id, whole, &self.thread).unwrap())
    }
}

fn text(thread: &Thread) -> String {
    match &thread.entry_by_key("a1").unwrap().kind {
        EntryKind::AgentMessage(message) => message.markdown.to_string(),
        other => panic!("no answer: {other:?}"),
    }
}

/// Whether `marked` carries the answer's growth alone.
fn adds(marked: &Marked) -> bool {
    serde_json::to_string(marked).unwrap().contains("\"grown\"")
}

#[test]
fn a_feed_sends_what_came_after_and_the_whole_thread_once_an_answer_was_lost() {
    let mut server = Server::new();
    let feed = server.feeds.subscribe_as("tab");
    let mut mirror = Mirror::default();
    mirror.lay(server.take(feed, true)).unwrap();
    server.say("→");
    server.say(" more");
    let marked = server.take(feed, false);
    assert!(adds(&marked), "coalesced pieces are one addition");
    mirror.lay(marked).unwrap();
    assert_eq!(text(mirror.thread()), "é→ more");

    server.say(" lost");
    let _lost = server.take(feed, false);
    server.say(" next");
    let late = server.take(feed, false);
    assert!(adds(&late));
    assert!(mirror.lay(late).is_err(), "it goes on from what never came");
    assert_eq!(text(mirror.thread()), "é→ more", "nothing is laid in a wrong place");
    mirror.lay(server.take(feed, true)).unwrap();
    server.say("!");
    let marked = server.take(feed, false);
    assert!(adds(&marked), "additions go on after the whole thread");
    mirror.lay(marked).unwrap();
    assert_eq!(text(mirror.thread()), text(&server.thread));
}

#[test]
fn an_addition_at_another_length_is_a_gap_though_the_revisions_fit() {
    let mut server = Server::new();
    let feed = server.feeds.subscribe_as("tab");
    let first = server.take(feed, true);
    let mut mirror = Mirror::default();
    let mut other = Thread::new(ThreadId::from("t"), "claude", "/w");
    other.apply(Update::Put {
        lane: Lane::Main,
        key: Some("a1".into()),
        at: SystemTime::UNIX_EPOCH,
        entry: EntryKind::AgentMessage(AgentMessage {
            markdown: "another length".into(),
            streaming: true,
        }),
    });
    let wrong = Batch {
        thread: Arc::new(other),
        changes: vec![Change::Cleared],
        signals: Vec::new(),
    };
    mirror
        .lay(Marked {
            delta: Delta::Whole(wrong),
            mark: first.mark,
        })
        .unwrap();
    server.update(
        Update::Append {
            key: "a1".into(),
            text: "x".into(),
        },
        &[Signal::StreamGap],
    );
    let at = mirror.at();
    let gap = mirror.lay(server.take(feed, false)).unwrap_err();
    assert_eq!(gap.signals, [Signal::StreamGap], "its control events are handed on");
    assert_eq!((mirror.at(), text(mirror.thread())), (at, "another length".into()));
}

#[test]
fn what_a_newer_server_tells_beyond_this_version_is_a_gap_or_left_out() {
    let mut server = Server::new();
    let feed = server.feeds.subscribe_as("tab");
    let mut mirror = Mirror::default();
    mirror.lay(server.take(feed, true)).unwrap();
    let say = Update::Append {
        key: "a1".into(),
        text: "x".into(),
    };
    server.update(say, &[Signal::Ready]);
    let marked = serde_json::to_string(&server.take(feed, false)).unwrap();
    let signal = marked.replace(r#""signals":["ready"]"#, r#""signals":[{"dreamt":{"of":1}},"ready"]"#);
    assert_ne!(signal, marked);
    let batch = mirror.lay(serde_json::from_str(&signal).unwrap()).unwrap();
    assert_eq!(batch.signals, [Signal::Ready], "the unknown event is left out");

    server.say("y");
    let marked = serde_json::to_string(&server.take(feed, false)).unwrap();
    let change = marked.replace(r#""changes":["#, r#""changes":[{"folded":3},"#);
    assert_ne!(change, marked);
    assert!(
        mirror.lay(serde_json::from_str(&change).unwrap()).is_err(),
        "an unknown change is read with the whole thread"
    );
    mirror.lay(server.take(feed, true)).unwrap();
    assert_eq!(text(mirror.thread()), "éxy");
}

fn scripted() -> (Registry, SessionId) {
    let wake: Arc<dyn Wake> = Arc::new(|_: SessionId| {});
    let mut registry = Registry::new(ide_process::Supervisor::new(), wake);
    let launch = Launch::new(
        AgentPath::Scripted(Script::new(Vec::new())),
        std::env::temp_dir(),
        Vec::new(),
        UserChoices::default(),
    );
    let session = registry
        .start(launch, Box::new(UserRule))
        .expect("the scripted session");
    (registry, session)
}

fn opened(driver: &mut Driver, key: &str) -> OpenedFeed {
    match sent(&driver.apply(sent(&Command::Open(key.into())))) {
        Reply::Opened(Some(opened)) => *opened,
        other => panic!("a running session opens a feed: {other:?}"),
    }
}

fn read(driver: &mut Driver, asks: &[(SubscriberId, bool)]) -> FeedsRead {
    let generation = driver.generation();
    let asks = (asks.iter())
        .map(|(subscriber, whole)| FeedAsk {
            subscriber: *subscriber,
            whole: *whole,
            generation,
        })
        .collect();
    match sent(&driver.apply(sent(&Command::Read(asks)))) {
        Reply::Read(read) => *read,
        other => panic!("a read answers with what it found: {other:?}"),
    }
}

#[test]
fn opening_a_feed_answers_with_everything_and_its_key_finds_it_again() {
    let (mut registry, session) = scripted();
    let driver = registry.get_mut(session).expect("the driver");
    let first = opened(driver, "tab-1");
    assert!(matches!(&first.first.delta, Delta::Whole(batch) if batch.is_redraw()));
    assert_eq!(first.state, driver.state());
    let again = opened(driver, "tab-1");
    assert_eq!(again.subscriber, first.subscriber, "a lost answer adds no second feed");
    assert!(matches!(again.first.delta, Delta::Whole(_)));
    assert_ne!(opened(driver, "tab-2").subscriber, first.subscriber);
    driver.stop();
    assert!(matches!(
        driver.apply(Command::Open("late".into())),
        Reply::Opened(None)
    ));
}

#[test]
fn one_read_answers_for_several_feeds_and_brings_the_offer_only_where_it_may_have_changed() {
    let (mut registry, session) = scripted();
    let driver = registry.get_mut(session).expect("the driver");
    let (one, two) = (opened(driver, "1").subscriber, opened(driver, "2").subscriber);
    let unknown = SubscriberId(99);
    let found = read(driver, &[(one, false), (two, false), (unknown, false)]);
    assert!(found.offered.is_none(), "nothing changed");
    assert_eq!(found.state, driver.state());
    let ids: Vec<_> = (found.feeds.iter()).map(|(id, taken)| (*id, taken.is_some())).collect();
    assert_eq!(ids, [(one, true), (two, true), (unknown, false)]);
    assert!(
        matches!(&found.feeds[0].1, Some(Marked { delta: Delta::Patch { changes, .. }, .. }) if changes.is_empty())
    );

    let found = read(driver, &[(one, true), (two, false)]);
    assert!(
        found.offered.is_some(),
        "a copy that missed a batch may have missed the news"
    );
    assert!(matches!(&found.feeds[0].1, Some(marked) if matches!(marked.delta, Delta::Whole(_))));
    assert!(matches!(&found.feeds[1].1, Some(marked) if matches!(marked.delta, Delta::Patch { .. })));

    driver.publish(&[], &[Signal::Capabilities]);
    assert!(read(driver, &[(one, false)]).offered.is_some(), "the agent told of it");
    assert!(read(driver, &[(one, false)]).offered.is_none());
    for _ in 0..=crate::feed::MAX_SIGNALS {
        driver.publish(&[], &[Signal::StreamGap]);
    }
    let found = read(driver, &[(one, false)]);
    assert!(
        found.offered.is_some(),
        "an event that was lost may have told of it (C23)"
    );
    driver.stop();
    assert!(read(driver, &[(one, false)]).state.ended);
}

#[test]
fn a_batch_of_a_newer_kind_loses_only_its_own_feed_and_an_unknown_offer_only_the_offer() {
    let (mut registry, session) = scripted();
    let driver = registry.get_mut(session).expect("the driver");
    let (one, two) = (opened(driver, "1").subscriber, opened(driver, "2").subscriber);
    let asks = [one, two].map(|subscriber| FeedAsk {
        subscriber,
        whole: true,
        generation: driver.generation(),
    });
    let mut came = serde_json::to_value(driver.apply(Command::Read(asks.to_vec()))).unwrap();
    driver.stop();
    let batch = came["read"]["feeds"][0]["batch"].as_object_mut().unwrap();
    batch.retain(|name, _| name == "mark");
    batch.insert("woven".into(), serde_json::json!({"threads": 2}));
    came["read"]["offered"]["offer"] = serde_json::json!("everything");
    let Reply::Read(read) = serde_json::from_str(&came.to_string()).unwrap() else {
        panic!("the read stays readable: {came}");
    };
    assert_eq!(read.unread, [one], "it missed its batch, rather than being gone there");
    assert!(matches!(&read.feeds[..], [(there, Some(_))] if *there == two));
    assert!(read.offered.is_some_and(|offered| offered.offer.is_none()));
}

#[test]
fn a_read_that_names_another_generation_finds_no_feed_and_drains_none() {
    let (mut registry, session) = scripted();
    let driver = registry.get_mut(session).expect("the driver");
    let opened = opened(driver, "1");
    let (subscriber, generation) = (opened.subscriber, opened.first.mark.generation);
    driver.publish(&[], &[Signal::Capabilities]);
    let mut ask = |generation| {
        let ask = FeedAsk {
            subscriber,
            whole: false,
            generation,
        };
        match sent(&driver.apply(sent(&Command::Read(vec![ask])))) {
            Reply::Read(read) => read.feeds[0].1.clone(),
            other => panic!("a read answers with what it found: {other:?}"),
        }
    };
    assert!(
        ask(generation.wrapping_add(1)).is_none(),
        "a number of an earlier driver"
    );
    let taken = ask(generation).expect("its own feed");
    assert!(taken.tells_offer(), "the read before took nothing from it");
    driver.stop();
}
