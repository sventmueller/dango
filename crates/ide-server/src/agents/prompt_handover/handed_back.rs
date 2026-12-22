//! How the agents' thread learns what became of a prompt whose session ended before it went (X1): its client hands the
//! text back to the user as it hears of the end, and until the server knows that it did, the prompt stays kept.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use ide_session::{Batch, Command, Delivery, Delta, Marked, Reply, SessionId, Signal, SubscriberId};
use ide_thread::Update;

use super::super::kept_prompts::{self, TakenBack};
use super::super::queue::{Kind, Queued};
use super::super::{Agents, Book};
use super::{place_in, requeue, unclear_key};

type Followers = HashMap<u64, HashSet<(SessionId, SubscriberId)>>;

impl Agents {
    /// Client `client` sent a sign of life, which shows that it has what went out to it a while ago.
    pub(crate) fn lives(&self, client: u64) {
        let taken = kept_prompts::lock(&self.kept).taken_back(client, None, Instant::now());
        if !taken.is_empty() {
            let job = move |book: &mut Book| take_down(book, taken);
            self.post(Queued::plain(Kind::Internal, Box::new(job)));
        }
    }
}

impl Agents {
    /// An answer to client `client` was refused for want of room instead, so it did not hear of an end it told of.
    pub(crate) fn went_unheard(&self, client: u64) {
        kept_prompts::lock(&self.kept).went_unheard(client);
    }
}

/// Whether `client` holds a feed of `session`.
pub(super) fn follows(followers: &Followers, client: u64, session: SessionId) -> bool {
    (followers.get(&client)).is_some_and(|held| held.iter().any(|(followed, _)| *followed == session))
}

/// Client `client` calls on `session` again, which shows that it has the answers before. Where `command` asks for a
/// prompt of its own that waited as the session ended, the answer returned gives it back.
pub(in super::super) fn came_back(
    book: &mut Book,
    (client, session): (u64, SessionId),
    command: &Command,
) -> Option<Reply> {
    if !asks_anew(command) {
        let taken = kept_prompts::lock(&book.kept).taken_back(client, Some(session.get()), Instant::now());
        take_down(book, taken);
    }
    let Command::Delivery(turn) = command else {
        return None;
    };
    let back = kept_prompts::lock(&book.kept).asked_back(client, (session.get(), *turn), Instant::now());
    back.then_some(Reply::Delivery(Delivery::Cancelled))
}

/// Whether a client sends `command` as it missed an answer.
fn asks_anew(command: &Command) -> bool {
    match command {
        Command::Open(_) => true,
        Command::Read(asks) => asks.iter().any(|ask| ask.whole),
        _ => false,
    }
}

/// Takes in that `reply` goes to `client`, which may tell it of the end of `session`.
pub(in super::super) fn told(book: &Book, (client, session): (u64, SessionId), reply: &Reply) {
    if tells_end(reply) {
        kept_prompts::lock(&book.kept).heard_end(client, session.get(), Instant::now());
    }
}

/// Client `client` closed a feed of `session`.
pub(in super::super) fn left(book: &mut Book, client: u64, session: SessionId) {
    if !follows(&book.followers, client, session) && kept_prompts::lock(&book.kept).left(client, session.get()) {
        settled(book);
    }
}

/// Client `client` lost its connection.
pub(in super::super) fn gone(book: &mut Book, client: u64) {
    let released = kept_prompts::lock(&book.kept).disconnected(client);
    if released {
        settled(book);
    }
}

/// Tells of the prompts no client is about to take back any more where their conversations run again already.
pub(in super::super) fn settled(book: &mut Book) {
    for session in book.registry.ids() {
        if (book.registry.get(session)).is_some_and(|driver| !driver.is_ended()) {
            let place = place_in(book, session);
            requeue(book, session, &place);
        }
    }
}

/// Has the prompts `taken` back wait nowhere any more, nor the threads tell of them.
fn take_down(book: &mut Book, taken: Vec<TakenBack>) {
    for TakenBack { key, told, waited } in taken {
        if let Some(driver) = told.and_then(|session| book.registry.get_mut(SessionId::new(session))) {
            driver.tell(vec![Update::Remove { key: unclear_key(&key) }]);
        }
        if let Some(driver) = book.registry.get_mut(SessionId::new(waited.0)) {
            driver.withdraw(waited.1);
        }
    }
}

/// Whether `reply` tells of its session's end.
fn tells_end(reply: &Reply) -> bool {
    let ends = |signals: &[Signal]| signals.iter().any(|signal| matches!(signal, Signal::Ended { .. }));
    let batch = |batch: &Batch| ends(&batch.signals);
    let delta = |delta: &Delta| match delta {
        Delta::Whole(whole) => batch(whole),
        Delta::Patch { signals, .. } => ends(signals),
    };
    let marked = |marked: &Marked| delta(&marked.delta);
    match reply {
        Reply::Batch(taken) => taken.as_ref().is_some_and(batch),
        Reply::Read(read) => (read.feeds.iter()).any(|(_, taken)| taken.as_ref().is_some_and(marked)),
        Reply::Opened(opened) => opened.as_deref().is_some_and(|opened| marked(&opened.first)),
        _ => false,
    }
}
