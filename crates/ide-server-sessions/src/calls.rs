//! The calls to a server's session as the lanes make them, off the main thread: commands under the tab's id where the
//! server runs each id at most once (E424), feeds opened under a key and read with their revisions (E427, E428), and
//! what the reply tells apart: a session the server does not run, a server out of reach, an answer that did not come
//! and a message one side could not read (E426, E434).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use ide_agent_host::reach::Unreached;
use ide_server_client::{AskError, Client, Front, SessionOutcome};
use ide_session::{
    Command, FeedAsk, HandleCall, HandleReply, LaunchError, Marked, PortableLaunch, Reply, SessionState, SubscriberId,
};
use ide_wire::{Refusal, refusal};

use super::Opening;
use super::health::Backoff;
use super::lane::Step;
use super::mirror::{Asked, Opened, Read, Rejoined};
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
        // It did not run now, which says nothing of the session (E473).
        AskError::Refused(why) if why.passing => Unreached::Unreachable,
        AskError::Refused(_) => Unreached::Gone,
        AskError::Unsupported(why) => not_taken(why),
        AskError::Unreadable(_) => Unreached::Mismatch,
    }
}

/// What a call the server does not take for `why` means: one it does not know fails alone (E486), one it could not read
/// says that the two do not understand each other.
pub(super) fn not_taken(why: &Refusal) -> Unreached {
    if why.is(refusal::UNKNOWN) {
        Unreached::Unsupported
    } else {
        Unreached::Mismatch
    }
}

/// What the failure of a call means without which the app cannot follow a session at all.
fn needed(why: Unreached) -> Unreached {
    match why {
        Unreached::Unsupported => Unreached::Mismatch,
        why => why,
    }
}

/// What a session's outcome means for the tab; `None` while asking again under the same id may tell more.
pub(super) fn settled<T>(outcome: SessionOutcome<T>) -> Option<Result<T, Unreached>> {
    match outcome {
        SessionOutcome::Answered(reply) => Some(Ok(reply)),
        SessionOutcome::Absent | SessionOutcome::Refused(_) | SessionOutcome::Untrusted(_) => {
            Some(Err(Unreached::Gone))
        }
        SessionOutcome::Running | SessionOutcome::Unanswered | SessionOutcome::Busy(_) => None,
        SessionOutcome::Unclear(_) => Some(Err(Unreached::Unknowable)),
        SessionOutcome::NotSent => Some(Err(Unreached::Unreachable)),
        SessionOutcome::Unsupported(why) => Some(Err(not_taken(&why))),
        SessionOutcome::Unreadable(_) => Some(Err(Unreached::Mismatch)),
    }
}

/// Asks `ask` until it settles, at most `left` times, a pause apart on the lane that runs it (E430), then hands
/// `done` the outcome; one that did not settle by then is unclear.
pub(super) fn asking<T: Send + 'static>(
    ask: impl FnMut() -> Option<Result<T, Unreached>> + Send + 'static,
    done: impl FnOnce(Result<T, Unreached>) + Send + 'static,
    left: usize,
) -> Step {
    asking_then(
        ask,
        move |settled| {
            done(settled);
            Step::Done
        },
        left,
    )
}

/// [`asking`] where `then` says what the lane does next with the outcome.
pub(super) fn asking_then<T: Send + 'static>(
    ask: impl FnMut() -> Option<Result<T, Unreached>> + Send + 'static,
    then: impl FnOnce(Result<T, Unreached>) -> Step + Send + 'static,
    left: usize,
) -> Step {
    ask_again(ask, then, left, false)
}

fn ask_again<T: Send + 'static>(
    mut ask: impl FnMut() -> Option<Result<T, Unreached>> + Send + 'static,
    then: impl FnOnce(Result<T, Unreached>) -> Step + Send + 'static,
    left: usize,
    went_out: bool,
) -> Step {
    match ask() {
        // An earlier ask went out and may have run, so a connection that closed since leaves it unclear (E424).
        Some(Err(Unreached::Unreachable)) if went_out => then(Err(Unreached::Unanswered)),
        Some(settled) => then(settled),
        None if left <= 1 => then(Err(Unreached::Unanswered)),
        None => Step::Again(RUNNING, Box::new(move || ask_again(ask, then, left - 1, true))),
    }
}

/// Asks `client`'s server for the session the agent knows as `resume` until it says, at most [`ASKS`] times, and goes on
/// with `then`; a list only reads, so one that expired is asked for again.
pub(super) fn running_then(
    client: Arc<Client>,
    resume: String,
    then: impl FnOnce(Result<Option<u64>, Unreached>) -> Step + Send + 'static,
) -> Step {
    let ask = move || match client.session_list(READ) {
        Ok(list) => Some(Ok((list.sessions.into_iter())
            .find(|entry| entry.resume.as_deref() == Some(resume.as_str()))
            .map(|entry| entry.id))),
        Err(error) => {
            ide_core::diag::report("server", format!("no list of the sessions for a start: {error:?}"));
            (!matches!(error, AskError::Expired)).then_some(Err(Unreached::Unanswered))
        }
    };
    asking_then(ask, then, ASKS)
}

/// How often a feed is opened before the tab hears that its session did not answer.
const OPENS: usize = 5;

/// Opens what `open` opens in `way`'s server, again after growing pauses while the server has no room for the thread
/// now (E473), then goes on with `then`; opening again under the same key opens nothing twice.
pub(super) fn opening<T: Send + 'static>(
    way: Arc<dyn Way>,
    open: impl FnMut(&dyn Way) -> Result<T, Unreached> + Send + 'static,
    then: impl FnOnce(Result<T, Unreached>) -> Step + Send + 'static,
) -> Step {
    open_again(way, open, then, Backoff::default(), OPENS)
}

fn open_again<T: Send + 'static>(
    way: Arc<dyn Way>,
    mut open: impl FnMut(&dyn Way) -> Result<T, Unreached> + Send + 'static,
    then: impl FnOnce(Result<T, Unreached>) -> Step + Send + 'static,
    mut pauses: Backoff,
    left: usize,
) -> Step {
    match open(&*way) {
        Err(Unreached::Unreachable) if left > 1 && way.is_open() => Step::Again(
            pauses.next_pause(),
            Box::new(move || open_again(way, open, then, pauses, left - 1)),
        ),
        opened => then(opened),
    }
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

/// Ends the feed `there` of session `id`, of that generation (E473).
pub(super) fn leave(way: &dyn Way, id: u64, (subscriber, generation): (SubscriberId, u64)) -> Result<Reply, Unreached> {
    way.plain(id, &Command::Close { subscriber, generation }, COMMAND)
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
    settled(client.start_once(key, launch, COMMAND))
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

/// A new feed of session `id` under `key`, with its first batch, the whole thread, the offer, the settings and the
/// flags (E462). A tab just opened waits for it, so its thread takes the next turn.
pub(super) fn open(way: &dyn Way, id: u64, key: &str) -> Result<Opening, Unreached> {
    open_in_turn(way, id, key, &Arc::new(true.into()))
}

/// [`open`] in the turn of the session that is on screen while `front` says so (E471).
fn open_in_turn(way: &dyn Way, id: u64, key: &str, front: &Front) -> Result<Opening, Unreached> {
    let _turn = way.turn(front);
    let opened = way.plain(id, &Command::Open(key.to_owned()), READ);
    let Reply::Opened(Some(opened)) = opened.map_err(needed)? else {
        return Err(Unreached::Gone);
    };
    let mut copy = ide_session::Mirror::default();
    let first = copy.lay(opened.first).map_err(|_| Unreached::Mismatch)?;
    let feed = Opened {
        there: opened.subscriber,
        key: key.to_owned(),
        copy,
        first,
    };
    let learned = (opened.offered.offer, opened.offered.settings);
    Ok((feed, opened.state.kind, (learned, opened.state)))
}

/// The session's flags; `None` where the server did not say.
pub(super) fn state(way: &dyn Way, id: u64) -> Result<SessionState, Unreached> {
    match way.plain(id, &Command::State, READ).map_err(needed)? {
        Reply::State(state) => Ok(state),
        _ => Err(Unreached::Mismatch),
    }
}

/// What each of `feeds` holds, by the tab's subscriber: the whole thread for those that missed a batch (E427); with the
/// flags, and the offer and settings where the agent said they changed or a signal that may have said so was lost
/// (C23). `Mismatch` where the answer could not be read, which asking again does not change (E471).
pub(super) fn read(way: &dyn Way, id: u64, feeds: &[Asked]) -> Result<Read, Unreached> {
    let asks = (feeds.iter())
        .map(|feed| FeedAsk {
            subscriber: feed.there,
            whole: feed.whole,
            generation: feed.generation,
        })
        .collect();
    let mut read = Read::default();
    let mut unread = Vec::new();
    let mut found: HashMap<SubscriberId, Marked> = match way.plain(id, &Command::Read(asks), READ).map_err(needed) {
        Ok(Reply::Read(found)) => {
            read.state = Some(found.state);
            read.learned = found.offered.map(|offered| (offered.offer, offered.settings));
            unread = found.unread;
            (found.feeds.into_iter())
                .filter_map(|(there, taken)| Some((there, taken?)))
                .collect()
        }
        Err(Unreached::Gone) => HashMap::new(),
        Ok(_) | Err(Unreached::Mismatch) => return Err(Unreached::Mismatch),
        // What the read drained there is lost with its answer, so every feed takes the whole thread next (F19).
        Err(_) => {
            read.failed = feeds.iter().map(|feed| feed.tab).collect();
            return Ok(read);
        }
    };
    let (missed, feeds): (Vec<&Asked>, Vec<&Asked>) = feeds.iter().partition(|feed| unread.contains(&feed.there));
    read.failed = missed.iter().map(|feed| feed.tab).collect();
    read.feeds = (feeds.iter())
        .map(|feed| {
            let marked = found.remove(&feed.there);
            (feed.tab, marked.map(Box::new))
        })
        .collect();
    Ok(read)
}

/// What the app knows of a session it joins again: the agent's id, and each feed's key by the tab's subscriber.
pub(super) struct Before {
    pub(super) resume: Option<String>,
    pub(super) keys: Vec<(SubscriberId, String)>,
    /// Whether the session is on screen, as it is while the rejoin waits for its turn.
    pub(super) front: Front,
}

/// A session joined again, or left asleep.
pub(super) enum Joined {
    /// Its number there and what its feeds start with.
    Again(u64, Box<Rejoined>),
    /// It sleeps there under this number and this id of the agent's, and nothing woke it (E453).
    Asleep(u64, String),
}

/// Joins the session the app knew as `id` with `before` again, as [`rejoin`] does; where its tabs `rest` and it sleeps
/// there, it stays asleep, asked before any command that would wake it.
pub(super) fn join_again(way: &dyn Way, id: u64, before: &Before, rest: bool) -> Result<Joined, Unreached> {
    if let Some(resume) = before.resume.as_deref().filter(|_| rest)
        && let Some(there) = super::asleep::found(way, resume)?
    {
        return Ok(Joined::Asleep(there, resume.to_owned()));
    }
    rejoin(way, id, before).map(|(there, rejoined)| Joined::Again(there, Box::new(rejoined)))
}

/// The session the app knew as `id` with `before` on the new connection `way`: under the same number, or found by the
/// agent's id after the server started again; each feed opened under its key again, with a whole snapshot.
fn rejoin(way: &dyn Way, id: u64, before: &Before) -> Result<(u64, Rejoined), Unreached> {
    let resume = before.resume.as_deref();
    let (id, mut flags) = match state(way, id).and_then(|state| same_conversation(way, id, resume).map(|()| state)) {
        Ok(state) => (id, state),
        Err(Unreached::Gone) => {
            let found = way
                .running(resume.ok_or(Unreached::Gone)?, READ)?
                .ok_or(Unreached::Gone)?;
            (found, state(way, found)?)
        }
        Err(error) => return Err(error),
    };
    let mut feeds: Vec<(SubscriberId, Opened)> = Vec::new();
    let mut offered = None;
    for (tab, key) in &before.keys {
        let (opened, _, (offer, state)) = open_in_turn(way, id, key, &before.front)?;
        feeds.push((*tab, opened));
        offered = Some(offer);
        flags = state;
    }
    let rejoined = Rejoined {
        feeds,
        state: flags,
        offered,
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

#[cfg(test)]
pub(super) mod tests;
