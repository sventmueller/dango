//! An update and a new feed as one call each, with what a text gained alone (E462).

use std::io::Write;

use ide_session::SubscriberId;
use ide_thread::EntryKind;

use super::*;

/// `feed` as a read asks for it, the whole thread or what is new.
fn asked(feed: &mirror::Opened, whole: bool) -> mirror::Asked {
    mirror::Asked {
        tab: feed.there,
        there: feed.there,
        generation: feed.copy.at().map_or(0, |(generation, _)| generation),
        whole,
    }
}

/// The names of `commands`, as they cross.
fn names(commands: &[Command]) -> Vec<String> {
    (commands.iter())
        .map(
            |command| match serde_json::to_value(command).expect("a command crosses") {
                serde_json::Value::String(name) => name,
                tagged => {
                    let name = tagged.as_object().and_then(|tagged| tagged.keys().next().cloned());
                    name.unwrap_or_default()
                }
            },
        )
        .collect()
}

#[test]
fn an_update_and_a_new_feed_are_one_call_each() {
    let mut world = World::new("calls");
    world.send("first");
    world.settle_all();
    let there = world.there(&world.tab()).expect("a session");
    let net = Arc::clone(&world.net);
    let went = |calls: &[&str]| assert_eq!(names(&net.heard()), calls);
    let _ = net.heard();

    let (one, _, learned) = calls::open(&*net, there, "one").expect("a feed");
    went(&["open"]);
    assert!(learned.0.0.is_some(), "with what Claude offers");
    let (two, _, _) = calls::open(&*net, there, "two").expect("another feed");
    let _ = net.heard();

    let read = calls::read(&*net, there, &[asked(&one, false)]).expect("an answer");
    went(&["read"]);
    assert!(read.state.is_some() && read.learned.is_none(), "nothing changed");
    let both = [asked(&one, false), asked(&two, true)];
    let read = calls::read(&*net, there, &both).expect("an answer");
    went(&["read"]);
    assert!(read.feeds.len() == 2 && read.feeds.iter().all(|(_, taken)| taken.is_some()));

    let before = mirror::Before {
        resume: None,
        keys: vec![(one.there, "one".into()), (two.there, "two".into())],
        front: ide_server_client::Front::default(),
    };
    let joined = calls::join_again(&*net, there, &before, false);
    assert!(matches!(joined, Ok(Joined::Again(_, rejoined)) if rejoined.feeds.len() == 2));
    went(&["state", "open", "open"]);
    world.settle_all();
}

#[test]
fn a_read_whose_answer_is_lost_is_followed_by_one_of_the_whole_thread() {
    let world = World::new("calls-lost");
    let there = world.there(&world.tab()).expect("a session");
    let (feed, _, learned) = calls::open(&*world.net, there, "feed").expect("a feed");
    let tab = feed.there;
    let ask = asked(&feed, false);
    world.net.lose_reads(1);
    let lost = calls::read(&*world.net, there, &[ask]).expect("a read that failed");
    assert_eq!(lost.failed, [tab], "what it drained is gone (F19)");
    assert!(lost.feeds.is_empty());
    let mut mirror = mirror::Mirror::default();
    assert!(mirror.begin_read().is_some());
    assert_eq!(mirror.add_feed(feed, learned), tab);
    let Follows::Later(_, round) = mirror.end_read(Ok(lost), true).follows else {
        panic!("another read after a pause (E471)");
    };
    assert!(mirror.read_due(round));
    let feeds = mirror.begin_read().expect("a read starts");
    assert!(feeds[0].whole);
    let whole = calls::read(&*world.net, there, &feeds).expect("an answer");
    assert!(whole.learned.is_some(), "the lost answer may have told of a new offer");
    assert_eq!(mirror.end_read(Ok(whole), true).follows, Follows::Nothing);
    let unknown: SubscriberId = serde_json::from_str("9999").expect("a number");
    let stranger = mirror::Asked { there: unknown, ..ask };
    let read = calls::read(&*world.net, there, &[stranger]).expect("an answer");
    assert!(
        matches!(read.feeds[..], [(id, None)] if id == tab),
        "a feed the server does not know is joined again"
    );
}

/// The text of the answer that streams in `thread`, or did.
fn answer(thread: &Thread) -> String {
    let last = thread
        .entries(&Lane::Main)
        .iter()
        .rev()
        .find_map(|entry| match &entry.kind {
            EntryKind::AgentMessage(message) => Some(message.markdown.to_string()),
            _ => None,
        });
    last.unwrap_or_default()
}

#[test]
fn a_streamed_answer_grows_in_the_tab_as_in_the_server_over_lost_reads_and_a_reconnect() {
    let mut world = World::new("streamed");
    world.settle_all();
    let opened = world.agent.streams();
    world.send("tell me a story");
    let mut pieces = opened.recv_timeout(WAIT).expect("the agent answers");
    let mut said = String::new();
    for (n, piece) in ["Es war ", "einmal eine K", "öni", "gin →", " und", " 👩‍👩‍👧", ".", " Ende"]
        .into_iter()
        .enumerate()
    {
        match n {
            2 => world.net.lose_reads(1),
            5 => {
                world.cut();
                world.reconnect();
            }
            _ => {}
        }
        writeln!(pieces, "{piece}").expect("the agent reads on");
        said.push_str(piece);
        world.settle("the piece to show", |world| answer(&world.tab().thread()) == said);
    }
    assert!(world.gaps >= 1, "the lost batch was read whole (F19)");
    drop(pieces);
    world.settle_all();
    assert_eq!(answer(&world.tab().thread()), said);
    world.verdict(&["tell me a story"]);
    assert!(world.net.added(), "a text that grows crosses as what it gained");
}
