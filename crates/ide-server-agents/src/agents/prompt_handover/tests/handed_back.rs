use std::path::Path;
use std::sync::Arc;

use ide_session::{Delivery, FeedAsk, Marked, PortableLaunch, Signal, SubscriberId, TurnId};

use super::*;

fn by(hub: &Server, client: u64, session: u64, command: &Command) -> SessionReply {
    let (tell, heard) = std::sync::mpsc::channel();
    let content = Content::of(command).expect("serializes");
    let answer = move |reply| {
        let _ = tell.send(reply);
    };
    hub.agents()
        .command_told(caller(client), session, &content, Box::new(answer));
    match heard.recv_timeout(WAIT) {
        Ok(Reply::Answer(Some(reply))) => reply.read().expect("a reply"),
        other => panic!("no reply: {other:?}"),
    }
}

fn ends(marked: &Marked) -> bool {
    let signals = match &marked.delta {
        ide_session::Delta::Whole(batch) => &batch.signals,
        ide_session::Delta::Patch { signals, .. } => signals,
    };
    signals.iter().any(|signal| matches!(signal, Signal::Ended { .. }))
}

/// A feed by its subscriber and the generation that numbered it.
type Feed = (SubscriberId, u64);

/// Opens a feed under `key` as client `client`, and whether the session told of its end.
fn open(hub: &Server, client: u64, session: u64, key: &str) -> (Feed, bool) {
    match by(hub, client, session, &Command::Open(key.into())) {
        SessionReply::Opened(Some(opened)) => {
            let feed = (opened.subscriber, opened.first.mark.generation);
            (feed, ends(&opened.first))
        }
        other => panic!("no feed: {other:?}"),
    }
}

/// What waits in `feed` for client `client`, the whole thread if `whole`; `None` where it is not the client's.
fn read(hub: &Server, client: u64, session: u64, (subscriber, generation): Feed, whole: bool) -> Option<Marked> {
    let ask = FeedAsk {
        subscriber,
        whole,
        generation,
    };
    match by(hub, client, session, &Command::Read(vec![ask])) {
        SessionReply::Read(read) => read.feeds.into_iter().next().and_then(|(_, taken)| taken),
        other => panic!("nothing read: {other:?}"),
    }
}

/// A session of `launch` in `dir` whose agent works on a prompt while the one under `key` from client `client` waits,
/// with that prompt's turn.
fn busy(hub: &Server, launch: &PortableLaunch, client: u64, key: &str) -> (u64, TurnId) {
    let session = start_launch(hub.agents(), launch);
    if client == 1 {
        open(hub, client, session, "feed-1");
    }
    assert!(sent(&once_by(
        hub.agents(),
        client,
        session,
        &Command::Send(Prompt::new("first")),
        &format!("{key}-first")
    )));
    until(hub.agents(), session, "its agent took the first", || {
        !hub.agents().holds_prompt(&format!("session:{key}-first"))
    });
    let reply = once_by(hub.agents(), client, session, &Command::Send(Prompt::new("waits")), key);
    let Reply::Answer(Some(json)) = reply else {
        panic!("not taken: {reply:?}");
    };
    match json.read() {
        Ok(SessionReply::Sent(Ok(turn))) => (session, turn),
        other => panic!("not sent: {other:?}"),
    }
}

/// Has the agent of `session` in `dir` go away by itself.
fn die(hub: &Server, dir: &Path, session: u64) {
    std::fs::write(dir.join("dies"), "").expect("it dies at its next message");
    let message = ide_thread::UserMessage {
        text: "more".into(),
        ..ide_thread::UserMessage::default()
    };
    let _ = crate::sessions::command(hub.agents(), session, Command::Steer(message));
    let deadline = std::time::Instant::now() + WAIT;
    loop {
        match crate::sessions::command(hub.agents(), session, Command::State) {
            Some(SessionReply::State(state)) if state.ended => break,
            _ => assert!(std::time::Instant::now() < deadline, "its agent went away"),
        }
    }
    std::fs::remove_file(dir.join("dies")).expect("the next one lives");
}

fn hub(dir: &Path) -> (Arc<Server>, PortableLaunch) {
    let hub = Server::new();
    hub.agents().keep_prompts_in(dir.join("server-prompts"), || ());
    let mut launch = claude_stand_in(dir);
    launch.session_id = Some(CONVERSATION.into());
    (hub, launch)
}

fn again(launch: &PortableLaunch) -> PortableLaunch {
    let mut launch = launch.clone();
    launch.session_id = None;
    launch.resume = Some(CONVERSATION.into());
    launch
}

#[test]
fn a_prompt_whose_client_vanished_is_told_as_unclear_until_that_client_comes_back_for_it() {
    let dir = ide_core::testing::Scratch::new("server-handed-back-vanished");
    let (hub, launch) = hub(dir.path());
    let (first, _) = busy(&hub, &launch, 1, "v-1");
    // Its connection holds no more, which the server does not know yet as the agent ends.
    die(&hub, dir.path(), first);
    assert!(hub.agents().holds_prompt("session:v-1"), "nobody took it back (X1)");
    let second = start_launch(hub.agents(), &again(&launch));
    assert!(
        !warns(hub.agents(), second, "waits"),
        "its client may be about to take it back"
    );
    hub.agents().forget(1);
    until(hub.agents(), second, "the conversation that runs tells of it", || {
        warns(hub.agents(), second, "waits") && warns(hub.agents(), second, "ist unklar")
    });
    assert_eq!(
        kept_prompts::count_prints(&thread(hub.agents(), second), "waits"),
        0,
        "never sent on suspicion"
    );

    let (_, ended) = open(&hub, 2, first, "feed-1");
    assert!(
        ended,
        "the client on its new connection hears of the end and hands the prompt to the user"
    );
    assert!(hub.agents().holds_prompt("session:v-1"), "the answer may not arrive");
    by(&hub, 2, first, &Command::State);
    assert!(!hub.agents().holds_prompt("session:v-1"));
    until(hub.agents(), second, "shown once", || {
        !warns(hub.agents(), second, "waits")
    });
    end(hub.agents(), first);
    end(hub.agents(), second);
}

#[test]
fn a_prompt_its_client_takes_back_goes_once_the_client_shows_that_it_heard() {
    let dir = ide_core::testing::Scratch::new("server-handed-back-heard");
    let (hub, launch) = hub(dir.path());
    let (first, _) = busy(&hub, &launch, 1, "h-1");
    let (feed, ended) = open(&hub, 1, first, "feed-1");
    assert!(!ended);
    die(&hub, dir.path(), first);
    let told = read(&hub, 1, first, feed, false);
    assert!(ends(&told.expect("the feed is there")));
    assert!(hub.agents().holds_prompt("session:h-1"));
    read(&hub, 1, first, feed, true);
    assert!(
        hub.agents().holds_prompt("session:h-1"),
        "asked anew as the answer got lost"
    );
    read(&hub, 1, first, feed, false);
    assert!(!hub.agents().holds_prompt("session:h-1"));
    let second = start_launch(hub.agents(), &again(&launch));
    let shown = thread(hub.agents(), second);
    assert_eq!(kept_prompts::count_prints(&shown, "waits"), 0, "the user has it");
    assert!(!warns(hub.agents(), second, "waits"));
    end(hub.agents(), first);
    end(hub.agents(), second);
}

#[test]
fn a_client_that_missed_the_end_asks_for_its_prompt_and_gets_it_back_once() {
    let dir = ide_core::testing::Scratch::new("server-handed-back-asked");
    let (hub, launch) = hub(dir.path());
    let (session, turn) = busy(&hub, &launch, 1, "a-1");
    die(&hub, dir.path(), session);
    by(&hub, crate::agents::CLIENT, session, &Command::Delivery(turn));
    assert!(
        hub.agents().holds_prompt("session:a-1"),
        "a look for the iPhone leaves it to its client"
    );
    for _ in 0..2 {
        by(&hub, 2, session, &Command::Delivery(turn));
    }
    assert!(
        hub.agents().holds_prompt("session:a-1"),
        "another Mac's question takes nothing from it"
    );
    for arrived in [false, true] {
        let reply = by(&hub, 1, session, &Command::Delivery(turn));
        assert!(
            matches!(reply, SessionReply::Delivery(Delivery::Cancelled)),
            "also where the first answer got lost: {reply:?}"
        );
        assert_eq!(
            hub.agents().holds_prompt("session:a-1"),
            !arrived,
            "kept until its client shows that it has the answer"
        );
    }
    end(hub.agents(), session);
}

#[test]
fn a_start_nobody_waits_for_any_more_leaves_the_prompts_it_took_up() {
    let dir = ide_core::testing::Scratch::new("server-prompt-abandoned");
    let (hub, launch) = hub(dir.path());
    // No client follows the session, as a client that left its prompt to the server.
    let (first, _) = busy(&hub, &launch, 5, "l-1");
    die(&hub, dir.path(), first);
    std::fs::write(dir.path().join("silent"), "").expect("the next one shows nothing of what it took");
    let late = start_launch(hub.agents(), &again(&launch));
    let (tell, ended) = std::sync::mpsc::channel();
    let answer = move |reply| {
        let _ = tell.send(reply);
    };
    hub.agents().abandon(late, Box::new(answer));
    assert_eq!(ended.recv_timeout(WAIT), Ok(Ok(())));
    assert!(hub.agents().holds_prompt("session:l-1"), "nobody cancelled it");
    assert_eq!(hub.agents().prompt_queued_in("session:l-1"), None);
    end(hub.agents(), first);
}

#[test]
fn a_session_ended_by_the_prompts_client_takes_it_along_and_by_another_one_does_not() {
    let dir = ide_core::testing::Scratch::new("server-handed-back-ended");
    for (by, kept) in [(1, false), (2, true)] {
        let folder = dir.path().join(by.to_string());
        std::fs::create_dir(&folder).expect("a folder");
        let (hub, launch) = hub(&folder);
        let (session, _) = busy(&hub, &launch, 1, "e-1");
        die(&hub, &folder, session);
        let (tell, ended) = std::sync::mpsc::channel();
        let answer = move |reply| {
            let _ = tell.send(reply);
        };
        hub.agents().end_by(caller(by), session, Box::new(answer));
        assert_eq!(ended.recv_timeout(WAIT), Ok(Ok(())));
        assert_eq!(hub.agents().holds_prompt("session:e-1"), kept);
        let again = start_launch(hub.agents(), &again(&launch));
        if kept {
            until(hub.agents(), again, "shown as nobody took it back", || {
                warns(hub.agents(), again, "waits")
            });
        } else {
            assert!(!warns(hub.agents(), again, "waits"));
        }
        end(hub.agents(), again);
    }
}

#[test]
fn a_prompt_whose_agent_ended_before_it_named_the_conversation_goes_on_in_its_thread() {
    let dir = ide_core::testing::Scratch::new("server-prompt-unnamed");
    let (hub, mut launch) = hub(dir.path());
    launch.session_id = None;
    // No client follows the session, as a client that left its prompt to the server.
    let (first, _) = busy(&hub, &launch, 5, "n-1");
    die(&hub, dir.path(), first);
    assert!(hub.agents().holds_prompt("session:n-1"));
    let mut other = launch.clone();
    other.thread = None;
    let stranger = start_launch(hub.agents(), &other);
    assert_eq!(
        hub.agents().prompt_queued_in("session:n-1"),
        None,
        "another conversation"
    );
    launch.thread = Some(thread(hub.agents(), first));
    let second = start_launch(hub.agents(), &launch);
    until(
        hub.agents(),
        second,
        "the same thread's next agent took it (Y4)",
        || !hub.agents().holds_prompt("session:n-1"),
    );
    assert_eq!(kept_prompts::count_prints(&thread(hub.agents(), second), "waits"), 1);
    for session in [first, stranger, second] {
        end(hub.agents(), session);
    }
}

#[test]
fn a_feed_is_taken_from_and_closed_by_the_client_that_holds_it_alone() {
    let dir = ide_core::testing::Scratch::new("server-feeds-held");
    let (hub, launch) = hub(dir.path());
    let session = start_launch(hub.agents(), &launch);
    let (feed, _) = open(&hub, 1, session, "feed-1");
    let close = |generation| Command::Close {
        subscriber: feed.0,
        generation,
    };
    // As the number of an earlier connection's feed that another client's has now.
    assert!(matches!(by(&hub, 2, session, &close(feed.1)), SessionReply::Done));
    assert!(read(&hub, 2, session, feed, false).is_none());
    let stale = (feed.0, feed.1.wrapping_add(1));
    assert!(matches!(by(&hub, 1, session, &close(stale.1)), SessionReply::Done));
    assert!(
        read(&hub, 1, session, stale, false).is_none(),
        "of another generation (E473)"
    );
    assert!(read(&hub, 1, session, feed, false).is_some(), "still there");
    assert!(matches!(by(&hub, 1, session, &close(feed.1)), SessionReply::Done));
    assert!(read(&hub, 1, session, feed, false).is_none());
    end(hub.agents(), session);
}
