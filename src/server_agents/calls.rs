//! The calls to a server's session as the lanes make them, off the main thread: commands under the tab's id where the
//! server runs each id at most once (E424), feeds that subscribe under a key and read with their revisions (E427,
//! E428), and what the reply tells apart: a session the server does not run, a server out of reach, an answer that did
//! not come and a message one side could not read (E426, E434).

use std::time::Duration;

use ide_server::{AskError, Client, SessionOutcome};
use ide_session::{
    Command, HandleCall, HandleReply, LaunchError, Offer, PathKind, PortableLaunch, Reply, SessionState, SubscriberId,
};
use ide_thread::Capabilities;
use ide_ui_agent::Unreached;

use super::lane::Step;
use super::mirror::{Copy, Opened, Read, Rejoined, Taken, blank, learns};
use super::way::Way;

/// How long a command may take before its outcome counts as unclear and it is asked after under its id.
pub(super) const COMMAND: Duration = Duration::from_secs(10);
/// How long a read may take.
pub(super) const READ: Duration = Duration::from_secs(5);
/// How often a command or a start still running in the server is asked after under its id before it counts as
/// unclear, which the heartbeat then asks after (E424).
pub(super) const ASKS: usize = 3;
/// The pause before a command the server still runs is asked after again.
const RUNNING: Duration = Duration::from_millis(300);

/// What a call's failure means for the tab.
pub(super) fn unreached(error: &AskError) -> Unreached {
    match error {
        AskError::NotSent => Unreached::Unreachable,
        AskError::Closed | AskError::Expired => Unreached::Unanswered,
        AskError::Refused(_) => Unreached::Gone,
        AskError::Unsupported(_) | AskError::Unreadable(_) => Unreached::Mismatch,
    }
}

/// What a session's outcome means for the tab; `None` while asking again under the same id may tell more.
fn settled<T>(outcome: SessionOutcome<T>) -> Option<Result<T, Unreached>> {
    match outcome {
        SessionOutcome::Answered(reply) => Some(Ok(reply)),
        SessionOutcome::Absent | SessionOutcome::Refused(_) => Some(Err(Unreached::Gone)),
        SessionOutcome::Running | SessionOutcome::Unanswered => None,
        SessionOutcome::Unclear(_) => Some(Err(Unreached::Unknowable)),
        SessionOutcome::NotSent => Some(Err(Unreached::Unreachable)),
        SessionOutcome::Unsupported(_) | SessionOutcome::Unreadable(_) => Some(Err(Unreached::Mismatch)),
    }
}

/// Asks `ask` until it settles, at most `left` times, a pause apart on the lane that runs it (E430), then hands
/// `done` the outcome; one that did not settle by then is unclear.
pub(super) fn asking<T: Send + 'static>(
    ask: impl FnMut() -> Option<Result<T, Unreached>> + Send + 'static,
    done: impl FnOnce(Result<T, Unreached>) + Send + 'static,
    left: usize,
) -> Step {
    ask_again(ask, done, left, false)
}

fn ask_again<T: Send + 'static>(
    mut ask: impl FnMut() -> Option<Result<T, Unreached>> + Send + 'static,
    done: impl FnOnce(Result<T, Unreached>) + Send + 'static,
    left: usize,
    went_out: bool,
) -> Step {
    match ask() {
        // An earlier ask went out and may have run, so a connection that closed since leaves it unclear (E424).
        Some(Err(Unreached::Unreachable)) if went_out => done(Err(Unreached::Unanswered)),
        Some(settled) => done(settled),
        None if left <= 1 => done(Err(Unreached::Unanswered)),
        None => return Step::Again(RUNNING, Box::new(move || ask_again(ask, done, left - 1, true))),
    }
    Step::Done
}

/// One ask of `command` on session `id` under `once` where the tab named it, so asking again runs it at most once;
/// `None` while the server still runs it or its answer did not come.
pub(super) fn command(
    way: &dyn Way,
    id: u64,
    command: &Command,
    once: Option<&str>,
) -> Option<Result<Reply, Unreached>> {
    let Some(once) = once else {
        return Some(way.plain(id, command, COMMAND));
    };
    match way.once(id, once, command, COMMAND) {
        Some(outcome) => settled(outcome),
        None => Some(way.plain(id, command, COMMAND)),
    }
}

/// One ask of the handle's `call` on session `id` under `once`, so asking again runs it at most once (E424); `None`
/// while the server still runs it or its answer did not come.
pub(super) fn handle(
    way: &dyn Way,
    id: u64,
    call: &HandleCall,
    once: &str,
    wait: Duration,
) -> Option<Result<HandleReply, Unreached>> {
    match way.handle_once(id, once, call, wait) {
        Some(outcome) => settled(outcome),
        None => Some(way.handle(id, call, wait).ok_or(Unreached::Unanswered)),
    }
}

/// How a start in the server went.
pub(super) enum Start {
    /// The server runs the session under this number.
    There(u64),
    /// The agent did not start.
    Refused(LaunchError),
    /// The server did not take it, so the app's registry does.
    NotTaken,
    /// Whether it started is unclear; the start is not made again, so no second agent runs (E428).
    Unclear,
    /// The server and the app did not understand each other.
    Mismatch,
}

/// One ask of the start of `launch` in `client`'s server under `key`, made before the first; `None` while the server
/// still starts it.
pub(super) fn start(
    client: &Client,
    key: &str,
    launch: &PortableLaunch,
) -> Option<Result<Result<u64, LaunchError>, Unreached>> {
    unrepeated(settled(client.start_once(key, launch, COMMAND)), client.keeps_ids())
}

/// `outcome` as a server that `keeps_ids` or not lets it be asked again: one without ids would start a second agent
/// for a start asked again, so a start whose answer did not come is unclear at once (F16).
fn unrepeated<T>(outcome: Option<Result<T, Unreached>>, keeps_ids: bool) -> Option<Result<T, Unreached>> {
    match outcome {
        None if !keeps_ids => Some(Err(Unreached::Unanswered)),
        outcome => outcome,
    }
}

/// What a start's outcome means.
pub(super) fn started(outcome: Result<Result<u64, LaunchError>, Unreached>) -> Start {
    match outcome {
        Ok(Ok(id)) => Start::There(id),
        Ok(Err(error)) => Start::Refused(error),
        Err(Unreached::Unanswered | Unreached::Unknowable) => Start::Unclear,
        Err(Unreached::Mismatch) => Start::Mismatch,
        Err(_) => Start::NotTaken,
    }
}

/// A new feed of session `id` under `key`, with its first batch, the whole thread: with revisions where the server
/// keeps them, else as an older server feeds (R158).
pub(super) fn open(way: &dyn Way, id: u64, key: &str) -> Result<(Opened, PathKind), Unreached> {
    let marked = way.keeps_ids();
    let subscribe = match marked {
        true => Command::SubscribeAs(key.to_owned()),
        false => Command::Subscribe,
    };
    let Reply::Subscribed {
        subscriber: Some(there),
        kind,
    } = way.plain(id, &subscribe, READ)?
    else {
        return Err(Unreached::Gone);
    };
    let (copy, taken) = match marked {
        true => (
            Copy::Marked(ide_session::Mirror::default()),
            take(way, id, &Command::TakeWhole(there))?,
        ),
        false => (Copy::Plain(blank()), take(way, id, &Command::TakeDelta(there))?),
    };
    let mut copy = copy;
    let first = match (&mut copy, taken) {
        (Copy::Marked(mirror), Taken::Marked(marked)) => mirror.lay(*marked).map_err(|_| Unreached::Mismatch)?,
        (Copy::Plain(thread), Taken::Plain(delta)) => delta.into_batch(thread),
        _ => return Err(Unreached::Mismatch),
    };
    let opened = Opened {
        there,
        key: key.to_owned(),
        copy,
        first,
    };
    Ok((opened, kind))
}

/// What `command`, a take of a feed, found; `Gone` for a subscriber the server does not know.
fn take(way: &dyn Way, id: u64, command: &Command) -> Result<Taken, Unreached> {
    match way.plain(id, command, READ)? {
        Reply::Marked(Some(marked)) => Ok(Taken::Marked(marked)),
        Reply::Delta(Some(delta)) => Ok(Taken::Plain(delta)),
        _ => Err(Unreached::Gone),
    }
}

/// The agent's offer and settings.
pub(super) fn learn(way: &dyn Way, id: u64) -> (Option<Offer>, Option<Capabilities>) {
    let offer = match way.plain(id, &Command::Offer, READ) {
        Ok(Reply::Offer(offer)) => offer,
        _ => None,
    };
    let settings = match way.plain(id, &Command::Settings, READ) {
        Ok(Reply::Settings(settings)) => settings,
        _ => None,
    };
    (offer, settings)
}

/// The session's flags; `None` where the server did not say.
pub(super) fn state(way: &dyn Way, id: u64) -> Result<SessionState, Unreached> {
    match way.plain(id, &Command::State, READ)? {
        Reply::State(state) => Ok(state),
        _ => Err(Unreached::Mismatch),
    }
}

/// What each of `feeds` holds, by the tab's subscriber: the whole thread for those in `whole`, as they missed a batch
/// (E427); with the flags, and the offer and settings where the agent said they changed or a signal that may have said
/// so was lost (C23).
pub(super) fn read(way: &dyn Way, id: u64, feeds: &[(SubscriberId, SubscriberId)], whole: &[SubscriberId]) -> Read {
    let marked = way.keeps_ids();
    let mut read = Read::default();
    for (tab, there) in feeds {
        let command = match (marked, whole.contains(tab)) {
            (true, true) => Command::TakeWhole(*there),
            (true, false) => Command::TakeMarked(*there),
            (false, _) => Command::TakeDelta(*there),
        };
        match take(way, id, &command) {
            Ok(taken) => read.feeds.push((*tab, Some(taken))),
            Err(Unreached::Gone) => read.feeds.push((*tab, None)),
            // What the take drained there is lost with its answer, so the feed takes the whole thread next (F19).
            Err(_) => read.failed.push(*tab),
        }
    }
    let learned =
        (read.feeds.iter()).any(|(_, taken)| taken.as_ref().is_some_and(|taken| learns(taken) || taken.lost()));
    let learned = learned || !read.failed.is_empty();
    read.learned = learned.then(|| learn(way, id));
    read.state = state(way, id).ok();
    read
}

/// The session the app knew as `id` on the new connection `client`: under the same number, or found by the agent's
/// `resume` id after the server started again; each feed subscribed under its key again, with a whole snapshot. Where
/// the other side keeps no keys, the feeds it knew as `left` there end first, so none stays behind (R158).
pub(super) fn rejoin(
    way: &dyn Way,
    id: u64,
    resume: Option<&str>,
    keys: &[(SubscriberId, String)],
    left: &[SubscriberId],
) -> Result<(u64, Rejoined), Unreached> {
    let (id, state) = match state(way, id).and_then(|state| same_conversation(way, id, resume).map(|()| state)) {
        Ok(state) => {
            end_left(way, id, left);
            (id, state)
        }
        Err(Unreached::Gone) => {
            let found = resume
                .and_then(|resume| way.running(resume, READ))
                .ok_or(Unreached::Gone)?;
            (found, state(way, found)?)
        }
        Err(error) => return Err(error),
    };
    let mut feeds = Vec::new();
    for (tab, key) in keys {
        let (opened, _) = open(way, id, key)?;
        feeds.push((*tab, opened));
    }
    let (offer, settings) = learn(way, id);
    let rejoined = Rejoined {
        feeds,
        state: Some(state),
        offer,
        settings,
    };
    Ok((id, rejoined))
}

/// Whether session `id` there still holds the conversation `resume` the app knew it by; `Gone` where it names another,
/// as a number a server that lost its state gave anew, so the app does not follow a stranger's conversation (C16).
fn same_conversation(way: &dyn Way, id: u64, resume: Option<&str>) -> Result<(), Unreached> {
    let Some(resume) = resume else {
        return Ok(());
    };
    match way.handle(id, &HandleCall::SessionId, READ) {
        Some(HandleReply::Text(Some(there))) if there != resume => Err(Unreached::Gone),
        _ => Ok(()),
    }
}

/// Ends the feeds `left` of session `id` there, where the other side keeps no keys that would take them over.
fn end_left(way: &dyn Way, id: u64, left: &[SubscriberId]) {
    if !way.keeps_ids() {
        for there in left {
            let _ = way.plain(id, &Command::Unsubscribe(*there), READ);
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[test]
    fn a_call_tells_apart_what_did_not_go_out_what_got_no_answer_and_what_was_not_understood() {
        assert_eq!(unreached(&AskError::NotSent), Unreached::Unreachable);
        assert_eq!(unreached(&AskError::Expired), Unreached::Unanswered);
        assert_eq!(unreached(&AskError::Closed), Unreached::Unanswered);
        assert_eq!(unreached(&AskError::Refused("no".into())), Unreached::Gone);
        assert_eq!(unreached(&AskError::Unsupported("v".into())), Unreached::Mismatch);
        assert_eq!(unreached(&AskError::Unreadable("v".into())), Unreached::Mismatch);
    }

    #[test]
    fn only_a_command_still_running_or_unanswered_is_asked_after_again() {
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

    #[test]
    fn a_session_the_server_does_not_run_is_gone_and_cannot_be_joined() {
        let (_dir, _hub, client) = crate::server_agents::tests::served("calls-gone");
        let way: &dyn Way = &*client;
        assert_eq!(way.plain(9, &Command::State, READ).err(), Some(Unreached::Gone));
        assert_eq!(
            command(way, 9, &Command::StopTurn, Some("c-1")).map(|reply| reply.err()),
            Some(Some(Unreached::Gone))
        );
        assert!(matches!(open(way, 9, "k"), Err(Unreached::Gone)));
        assert!(matches!(
            rejoin(way, 9, Some("agent-1"), &[], &[]),
            Err(Unreached::Gone)
        ));
        assert_eq!(way.running("agent-1", READ), None);
        assert!(way.handle(9, &ide_session::HandleCall::SessionId, READ).is_none());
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

    /// A way that answers nothing and notes what it hears, keeping ids or not.
    struct Noting {
        keeps: bool,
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

        fn keeps_ids(&self) -> bool {
            self.keeps
        }

        fn handle(&self, _: u64, _: &ide_session::HandleCall, _: Duration) -> Option<ide_session::HandleReply> {
            None
        }

        fn running(&self, _: &str, _: Duration) -> Option<u64> {
            None
        }

        fn end(&self, _: u64, _: Duration) {}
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

        fn keeps_ids(&self) -> bool {
            true
        }

        fn handle(&self, _: u64, call: &HandleCall, _: Duration) -> Option<HandleReply> {
            matches!(call, HandleCall::SessionId).then(|| HandleReply::Text(Some(self.holds.to_owned())))
        }

        fn running(&self, _: &str, _: Duration) -> Option<u64> {
            None
        }

        fn end(&self, _: u64, _: Duration) {}
    }

    #[test]
    fn a_start_in_a_server_without_ids_is_not_asked_again_but_unclear() {
        assert_eq!(unrepeated::<u8>(None, true), None, "asked again under its key");
        assert_eq!(unrepeated::<u8>(None, false), Some(Err(Unreached::Unanswered)), "F16");
        assert_eq!(unrepeated(Some(Ok(4)), false), Some(Ok(4)));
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

    #[test]
    fn joining_again_where_no_keys_are_kept_ends_the_feeds_left_there_and_otherwise_keeps_them() {
        let there: SubscriberId = serde_json::from_str("7").unwrap();
        for keeps in [false, true] {
            let way = Noting {
                keeps,
                heard: std::sync::Mutex::default(),
            };
            end_left(&way, 3, &[there]);
            let heard = way.heard.lock().unwrap();
            let ended = (heard.iter()).any(|c| matches!(c, Command::Unsubscribe(gone) if *gone == there));
            assert_eq!(ended, !keeps);
        }
    }
}
