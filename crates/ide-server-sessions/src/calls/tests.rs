use ide_wire::{Refusal, refusal};

use super::*;
use crate::way::unreached;

#[test]
fn a_call_tells_apart_what_did_not_go_out_what_got_no_answer_and_what_was_not_understood() {
    assert_eq!(unreached(&AskError::NotSent), Unreached::Unreachable);
    assert_eq!(unreached(&AskError::Expired), Unreached::Unanswered);
    assert_eq!(unreached(&AskError::Closed), Unreached::Unanswered);
    assert_eq!(unreached(&AskError::Refused("no".into())), Unreached::Gone);
    assert_eq!(
        unreached(&AskError::Refused(Refusal::of(refusal::BUSY))),
        Unreached::Unreachable,
        "it did not run now, so the session is not shown as ended (E473)"
    );
    let not_taken = |code| unreached(&AskError::Unsupported(Refusal::of(code)));
    assert_eq!(not_taken(refusal::MALFORMED), Unreached::Mismatch);
    assert_eq!(
        not_taken(refusal::UNKNOWN),
        Unreached::Unsupported,
        "it fails alone (E486)"
    );
    assert_eq!(
        settled(SessionOutcome::<u8>::Unsupported(Refusal::of(refusal::UNKNOWN))),
        Some(Err(Unreached::Unsupported))
    );
    assert_eq!(unreached(&AskError::Unreadable("v".into())), Unreached::Mismatch);
}

#[test]
fn only_a_command_still_running_unanswered_or_refused_for_now_is_asked_after_again() {
    assert!(settled(SessionOutcome::<u8>::Busy("busy".into())).is_none(), "E473");
    assert_eq!(
        settled(SessionOutcome::<u8>::Refused("no".into())),
        Some(Err(Unreached::Gone))
    );
    assert!(settled(SessionOutcome::<u8>::Running).is_none());
    assert!(settled(SessionOutcome::<u8>::Unanswered).is_none());
    assert_eq!(settled(SessionOutcome::Answered(1)), Some(Ok(1)));
    assert_eq!(settled(SessionOutcome::<u8>::Absent), Some(Err(Unreached::Gone)));
    assert_eq!(
        settled(SessionOutcome::<u8>::Unclear("restart".into())),
        Some(Err(Unreached::Unknowable)),
        "unclear for good: it ran when the server stopped, so it is asked after no more (F12)"
    );
    assert_eq!(
        settled(SessionOutcome::<u8>::NotSent),
        Some(Err(Unreached::Unreachable))
    );
    assert_eq!(
        settled(SessionOutcome::<u8>::Unreadable("x".into())),
        Some(Err(Unreached::Mismatch))
    );
}

/// The agent's `agent-1` without feeds.
fn before() -> Before {
    Before {
        resume: Some("agent-1".into()),
        keys: Vec::new(),
        front: Front::default(),
    }
}

#[test]
fn a_session_the_server_does_not_run_is_gone_and_cannot_be_joined() {
    let (_dir, _hub, client) = crate::testing::served("calls-gone");
    let way: &dyn Way = &*client;
    assert_eq!(way.plain(9, &Command::State, READ).err(), Some(Unreached::Gone));
    assert_eq!(
        command(way, 9, &Command::StopTurn, Some("c-1")).map(|reply| reply.err()),
        Some(Some(Unreached::Gone))
    );
    assert!(matches!(open(way, 9, "k"), Err(Unreached::Gone)));
    assert!(matches!(rejoin(way, 9, &before()), Err(Unreached::Gone)));
    assert_eq!(way.running("agent-1", READ), Ok(None));
    assert!(way.handle(9, &ide_session::HandleCall::SessionId, READ).is_none());
}

/// A way whose answers to what it is asked cannot be read, which counts the asks.
#[derive(Default)]
struct Garbled {
    asks: std::sync::atomic::AtomicUsize,
}

impl Way for Garbled {
    fn plain(&self, _: u64, _: &Command, _: Duration) -> Result<Reply, Unreached> {
        self.asks.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Err(Unreached::Mismatch)
    }

    fn once(&self, _: u64, _: &str, _: &Command, _: Duration) -> Option<SessionOutcome<Reply>> {
        None
    }

    fn handle(&self, _: u64, _: &HandleCall, _: Duration) -> Option<HandleReply> {
        None
    }

    fn end(&self, _: u64, _: Duration) {}
}

#[test]
fn a_read_whose_answer_cannot_be_read_says_so_after_one_ask() {
    let there: SubscriberId = serde_json::from_str("7").unwrap();
    let feed = Asked {
        tab: there,
        there,
        generation: 0,
        whole: false,
    };
    let way = Garbled::default();
    let read = read(&way, 3, &[feed, feed]);
    assert_eq!(read.err(), Some(Unreached::Mismatch), "E471");
    assert_eq!(way.asks.into_inner(), 1);
}

/// Runs `step` and every ask it makes again at once, as the lane does after each pause.
pub(crate) fn through(step: Step) {
    let mut step = step;
    while let Step::Again(_, again) = step {
        step = again();
    }
}

#[test]
fn what_still_runs_is_asked_again_until_it_settles_and_is_unclear_after_the_last_ask() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let asks = std::sync::Arc::new(AtomicUsize::new(0));
    let (tell, heard) = std::sync::mpsc::channel();
    let counted = std::sync::Arc::clone(&asks);
    through(asking(
        move || (counted.fetch_add(1, Ordering::SeqCst) == 1).then_some(Ok(7)),
        move |settled| tell.send(settled).unwrap_or_default(),
        ASKS,
    ));
    assert_eq!(heard.try_recv().ok(), Some(Ok(7)), "settled on the second ask");
    let (tell, heard) = std::sync::mpsc::channel();
    let counted = std::sync::Arc::clone(&asks);
    through(asking(
        move || {
            counted.fetch_add(1, Ordering::SeqCst);
            None::<Result<u8, Unreached>>
        },
        move |settled| tell.send(settled).unwrap_or_default(),
        ASKS,
    ));
    assert_eq!(heard.try_recv().ok(), Some(Err(Unreached::Unanswered)));
    assert_eq!(asks.load(Ordering::SeqCst), 2 + ASKS);
}

#[test]
fn a_call_that_went_out_is_unclear_once_the_connection_closed_and_one_that_did_not_is_unreached() {
    for (first, expected) in [
        (None, Unreached::Unanswered),
        (Some(Err(Unreached::Unreachable)), Unreached::Unreachable),
    ] {
        let (tell, heard) = std::sync::mpsc::channel();
        let mut asks = 0;
        through(asking(
            move || {
                asks += 1;
                if asks == 1 {
                    first
                } else {
                    Some(Err::<u8, _>(Unreached::Unreachable))
                }
            },
            move |settled| tell.send(settled).unwrap_or_default(),
            ASKS,
        ));
        assert_eq!(heard.try_recv().ok(), Some(Err(expected)));
    }
}

/// A way that answers nothing and notes what it hears.
#[derive(Default)]
struct Noting {
    heard: std::sync::Mutex<Vec<Command>>,
}

impl Way for Noting {
    fn plain(&self, _: u64, command: &Command, _: Duration) -> Result<Reply, Unreached> {
        self.heard.lock().unwrap().push(command.clone());
        Err(Unreached::Gone)
    }

    fn once(&self, _: u64, _: &str, _: &Command, _: Duration) -> Option<SessionOutcome<Reply>> {
        None
    }

    fn handle(&self, _: u64, _: &ide_session::HandleCall, _: Duration) -> Option<ide_session::HandleReply> {
        None
    }

    fn end(&self, _: u64, _: Duration) {}
}

#[test]
fn a_closed_feed_is_named_with_its_generation() {
    let there: SubscriberId = serde_json::from_str("7").unwrap();
    let way = Noting::default();
    let _ = leave(&way, 3, (there, 4));
    let heard = way.heard.lock().unwrap();
    assert!(matches!(
        heard.as_slice(),
        [Command::Close { subscriber, generation: 4 }] if *subscriber == there
    ));
}

/// A way whose session 3 holds conversation `holds`.
struct Holding {
    holds: &'static str,
}

impl Way for Holding {
    fn plain(&self, _: u64, _: &Command, _: Duration) -> Result<Reply, Unreached> {
        Err(Unreached::Gone)
    }

    fn once(&self, _: u64, _: &str, _: &Command, _: Duration) -> Option<SessionOutcome<Reply>> {
        None
    }

    fn handle(&self, _: u64, call: &HandleCall, _: Duration) -> Option<HandleReply> {
        matches!(call, HandleCall::SessionId).then(|| HandleReply::Text(Some(self.holds.to_owned())))
    }

    fn end(&self, _: u64, _: Duration) {}
}

/// A way to a server whose session 3 is the agent's `agent-1`, asleep or not, and which notes what would wake it.
struct Sleeping {
    parked: bool,
    woken: std::sync::atomic::AtomicBool,
}

impl Sleeping {
    fn wake(&self) {
        self.woken.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Way for Sleeping {
    fn plain(&self, _: u64, command: &Command, _: Duration) -> Result<Reply, Unreached> {
        if let Command::Thread = command {
            return Ok(Reply::Thread(Box::new(ide_session::Mirror::default().thread().clone())));
        }
        self.wake();
        Err(Unreached::Unanswered)
    }

    fn once(&self, _: u64, _: &str, _: &Command, _: Duration) -> Option<SessionOutcome<Reply>> {
        self.wake();
        None
    }

    fn handle(&self, _: u64, _: &HandleCall, _: Duration) -> Option<HandleReply> {
        self.wake();
        None
    }

    fn sessions(&self, _: Duration) -> Option<Vec<ide_wire::SessionEntry>> {
        Some(vec![ide_wire::SessionEntry {
            id: 3,
            resume: Some("agent-1".into()),
            title: None,
            parked: self.parked,
        }])
    }

    fn end(&self, _: u64, _: Duration) {}
}

#[test]
fn a_session_asleep_stays_so_while_its_tabs_rest_and_is_joined_where_they_do_not() {
    let before = before();
    for (parked, rest, asleep) in [(true, true, true), (true, false, false), (false, true, false)] {
        let way = Sleeping {
            parked,
            woken: std::sync::atomic::AtomicBool::new(false),
        };
        let joined = join_again(&way, 3, &before, rest);
        let what = format!("parked {parked}, its tabs rest {rest}");
        assert_eq!(matches!(joined, Ok(Joined::Asleep(3, _))), asleep, "{what}");
        assert_eq!(way.woken.into_inner(), !asleep, "{what}");
    }
    let way = Sleeping {
        parked: true,
        woken: std::sync::atomic::AtomicBool::new(false),
    };
    let look = super::super::asleep::ask(&way, &["agent-1".to_owned()].into()).expect("a list");
    assert_eq!(look.threads.len(), 1, "the conversation is read");
    assert!(!way.woken.into_inner(), "without waking the session");
}

#[test]
fn a_number_that_holds_another_conversation_now_is_not_joined_again() {
    let way = Holding { holds: "agent-2" };
    assert_eq!(same_conversation(&way, 3, Some("agent-1")), Err(Unreached::Gone), "C16");
    assert_eq!(same_conversation(&way, 3, Some("agent-2")), Ok(()));
    assert_eq!(
        same_conversation(&way, 3, None),
        Ok(()),
        "a session that named none yet is taken as it is"
    );
}

/// What opening said, how often it asked and after which pauses, where the first `refused` opens find no room and the
/// connection stays `open` or not.
fn opened_after(refused: usize, open: bool) -> (Result<u8, Unreached>, usize, Vec<u64>) {
    struct Link(bool);
    impl Way for Link {
        fn plain(&self, _: u64, _: &Command, _: Duration) -> Result<Reply, Unreached> {
            Err(Unreached::Gone)
        }
        fn once(&self, _: u64, _: &str, _: &Command, _: Duration) -> Option<SessionOutcome<Reply>> {
            None
        }
        fn handle(&self, _: u64, _: &HandleCall, _: Duration) -> Option<HandleReply> {
            None
        }
        fn end(&self, _: u64, _: Duration) {}
        fn is_open(&self) -> bool {
            self.0
        }
    }
    let (tell, heard) = std::sync::mpsc::channel();
    let mut asks = 0;
    let mut step = opening(
        Arc::new(Link(open)),
        move |_| {
            asks += 1;
            if asks > refused {
                Ok(1)
            } else {
                Err(Unreached::Unreachable)
            }
        },
        move |opened| {
            tell.send(opened).unwrap();
            Step::Done
        },
    );
    let mut pauses = Vec::new();
    while let Step::Again(pause, again) = step {
        pauses.push(pause.as_secs());
        step = again();
    }
    (heard.try_recv().unwrap(), pauses.len() + 1, pauses)
}

#[test]
fn a_session_the_server_has_no_room_for_now_is_opened_again_further_and_further_apart() {
    assert_eq!(opened_after(0, true), (Ok(1), 1, Vec::new()));
    assert_eq!(opened_after(3, true), (Ok(1), 4, vec![1, 2, 4]));
    assert_eq!(
        opened_after(9, true),
        (Err(Unreached::Unreachable), OPENS, vec![1, 2, 4, 8])
    );
    assert_eq!(
        opened_after(1, false),
        (Err(Unreached::Unreachable), 1, Vec::new()),
        "a connection that ended has its own pauses"
    );
}

#[test]
fn a_start_asks_a_busy_server_again_for_its_sessions() {
    use std::io::Write;

    let dir = ide_core::testing::Scratch::new("calls-busy-list");
    let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let listening = endpoint.listen().unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listening.listener.accept().unwrap();
        let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
        let answers = [
            serde_json::json!({"result": {"instance": "i", "version": "1", "protocol": ide_wire::PROTOCOL,
                "capabilities": [ide_wire::capability::SESSIONS]}}),
            serde_json::json!({"error": {"code": -32000, "message": "later", "data": {"code": "busy", "passing": true}}}),
            serde_json::json!({"result": {"revision": 1, "sessions": [
                {"session": 40, "conversation": "agent-1", "title": null, "parked": false}]}}),
        ];
        for mut answer in answers {
            let Ok(Some(body)) = ide_process::framing::read(&mut reader) else {
                return;
            };
            let call: serde_json::Value = serde_json::from_slice(&body).unwrap();
            answer["jsonrpc"] = "2.0".into();
            answer["id"] = call["id"].clone();
            let frame = ide_process::framing::frame(answer.to_string().as_bytes());
            stream.write_all(&frame).unwrap();
        }
    });
    let client = Client::connect(&endpoint, ide_wire::ClientKind::Mac, "1").unwrap();
    let (tell, heard) = std::sync::mpsc::channel();
    through(running_then(Arc::new(client), "agent-1".into(), move |running| {
        let _ = tell.send(running);
        Step::Done
    }));
    assert_eq!(heard.try_recv().ok(), Some(Ok(Some(40))));
    server.join().unwrap();
}
