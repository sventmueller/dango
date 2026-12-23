//! The deliverer (E414): sends the prompts that wait in the outbox, at most a few at a time and one per thread in the
//! order they were sent (E421), again when the app comes to the front, the network comes back or a server answers,
//! and after a failure with a growing wait; what the Mac answers reaches the rows that show.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::time::Duration;

use ide_companion::deliver::{Deliverer, Delivery};
use objc2::MainThreadMarker;

use super::Entry;
use super::send;
use crate::app::with_outbox;
use crate::direct::route::Route;
use crate::remote::{self, Failure};

/// How long after coming to the front the outbox goes to every server, so those that answer directly are known by then.
const SETTLE: Duration = Duration::from_secs(2);

/// How long until the prompts iCloud may not take yet are looked at again.
const ICLOUD_AGAIN: Duration = Duration::from_secs(5);

/// What the Mac answered to a prompt the deliverer sent.
pub(crate) type Outcome = Delivery;

/// Hears of each answer while it says it still listens.
type Watcher = Box<dyn Fn(&str, &Outcome) -> bool>;

#[derive(Default)]
pub(crate) struct Deliveries {
    /// Which prompts go, rest and when they go again; `ide_companion`'s, so a test drives it on the Mac (E423).
    deliverer: RefCell<Deliverer>,
    watchers: RefCell<Vec<Watcher>>,
    /// The network path is watched.
    watching: Cell<bool>,
    /// The servers that answered directly last, by their records.
    servers: RefCell<HashSet<String>>,
    /// The sessions were listed in this run, so a prompt to a server tab has its session's current id.
    listed: Cell<bool>,
    /// Prompts no longer wait for the first try of a server that may take them directly.
    decided: Cell<bool>,
    /// A look at the prompts iCloud may not take yet is due.
    looking: Cell<bool>,
}

impl Deliveries {
    /// Notes that the sessions were listed; whether they were before in this run.
    pub(crate) fn listed(&self) -> bool {
        self.listed.replace(true)
    }

    pub(crate) fn was_listed(&self) -> bool {
        self.listed.get()
    }
}

fn with<T>(mtm: MainThreadMarker, f: impl FnOnce(&Deliveries) -> T) -> Option<T> {
    with_outbox(mtm, |store| f(&store.deliveries))
}

/// Has `watcher` hear of every answer for as long as it returns `true`.
pub(crate) fn watch(mtm: MainThreadMarker, watcher: impl Fn(&str, &Outcome) -> bool + 'static) {
    with(mtm, |deliveries| {
        deliveries.watchers.borrow_mut().push(Box::new(watcher))
    });
}

/// The app came to the front: the network path is watched from now on, and the outbox goes shortly.
pub(crate) fn foreground(mtm: MainThreadMarker) {
    let first = with(mtm, |deliveries| !deliveries.watching.replace(true)) == Some(true);
    if first {
        super::path_monitor::start(mtm);
        send::sweep_images(mtm);
    }
    remote::after(mtm, SETTLE, |mtm| {
        with(mtm, |deliveries| deliveries.decided.set(true));
        send::then(mtm, |mtm, _| kick(mtm));
    });
}

/// The server of `record` answered a direct read: one that did not before counts as reachable again, while any other
/// only lets what is due go.
pub(crate) fn answers(mtm: MainThreadMarker, record: String) {
    if with(mtm, |deliveries| deliveries.servers.borrow_mut().insert(record)) == Some(true) {
        kick(mtm);
    } else {
        pump(mtm);
    }
}

/// The server of `record` no longer answers directly.
pub(crate) fn silent(mtm: MainThreadMarker, record: &str) {
    with(mtm, |deliveries| deliveries.servers.borrow_mut().remove(record));
}

/// Every paired server was tried, so it is known which way each prompt goes.
pub(crate) fn settled(mtm: MainThreadMarker) {
    with(mtm, |deliveries| deliveries.decided.set(true));
    pump(mtm);
}

/// Something says the Mac may be reachable again: whatever rests goes now.
pub(crate) fn kick(mtm: MainThreadMarker) {
    with(mtm, |deliveries| deliveries.deliverer.borrow_mut().kick());
    pump(mtm);
}

/// The user asked to send prompt `id` again under its id.
pub(crate) fn again(mtm: MainThreadMarker, id: &str) {
    with(mtm, |deliveries| deliveries.deliverer.borrow_mut().again(id));
    pump(mtm);
}

/// Sends the first prompt of each thread that waits, while fewer than [`ide_companion::deliver::PARALLEL`] are on
/// their way and none of that thread is.
pub(crate) fn pump(mtm: MainThreadMarker) {
    // After a change of iCloud account the prompts wait until the user decides what becomes of them (E422).
    if crate::app::launched_with("-demo") || crate::icloud_account::holds_back(mtm) {
        return;
    }
    let mut queues = send::queues(mtm);
    if with(mtm, |deliveries| deliveries.decided.get()) == Some(false) {
        queues.retain(|queue| {
            let target = queue.first().map_or("", |entry| entry.command.action.target());
            !Route::to(target).undecided()
        });
    }
    let all = queues.len();
    queues.retain(|queue| {
        queue
            .first()
            .is_none_or(|entry| remote::has_way(mtm, entry.command.action.target()))
    });
    if queues.len() < all {
        look_again(mtm);
    }
    let going = with(mtm, |deliveries| deliveries.deliverer.borrow_mut().pick(queues)).unwrap_or_default();
    for entry in going {
        deliver(mtm, entry);
    }
}

/// Looks shortly at the prompts again that neither a server nor iCloud may take now, and asks iCloud for its account
/// where that is what they wait for.
fn look_again(mtm: MainThreadMarker) {
    if with(mtm, |deliveries| deliveries.looking.replace(true)) != Some(false) {
        return;
    }
    remote::after(mtm, ICLOUD_AGAIN, |mtm| {
        with(mtm, |deliveries| deliveries.looking.set(false));
        if !crate::icloud_account::is_known(mtm) {
            crate::app::with_cloud(mtm, crate::icloud_account::check);
        }
        pump(mtm);
    });
}

fn deliver(mtm: MainThreadMarker, entry: Entry) {
    let (id, assets) = (entry.command.id.clone(), entry.assets());
    crate::diag::note(&id, "sent from the outbox");
    tell(mtm, &id, &Outcome::Sending);
    remote::deliver(mtm, entry.command, assets, move |mtm, done| answered(mtm, &id, done));
}

/// Notes the Mac's answer `done` to prompt `id` in the outbox and on its row, and sends what waits behind it.
fn answered(mtm: MainThreadMarker, id: &str, done: Result<(), Failure>) {
    match &done {
        Ok(()) => {}
        Err(Failure::Refused(_)) => crate::diag::note(id, "refused"),
        Err(Failure::Unclear(why)) => {
            eprintln!("companion: unclear whether prompt {id} took effect: {why}");
            crate::diag::note(id, "unclear");
        }
        Err(Failure::Lost(why)) => {
            eprintln!("companion: prompt {id} still without an answer: {why}");
            crate::diag::note(id, "lost");
        }
    }
    let outcome = Delivery::of(done);
    if outcome.settles() {
        send::settle(&[id.to_owned()]);
    } else if let Some(note) = outcome.note() {
        send::note(mtm, id, note);
    }
    let rest = with(mtm, |deliveries| {
        deliveries.deliverer.borrow_mut().answered(id, &outcome)
    })
    .flatten();
    tell(mtm, id, &outcome);
    if let Some(rest) = rest {
        remote::after(mtm, rest.wait, move |mtm| {
            let current = with(mtm, |deliveries| deliveries.deliverer.borrow_mut().rested(rest.timer)) == Some(true);
            if current {
                pump(mtm);
            }
        });
    }
    pump(mtm);
}

/// Hands `outcome` of prompt `id` to the watchers, dropping those that no longer listen.
pub(crate) fn tell(mtm: MainThreadMarker, id: &str, outcome: &Outcome) {
    let Some(watchers) = with(mtm, |deliveries| deliveries.watchers.take()) else {
        return;
    };
    let mut listening: Vec<Watcher> = watchers.into_iter().filter(|watcher| watcher(id, outcome)).collect();
    with(mtm, |deliveries| {
        let mut watchers = deliveries.watchers.borrow_mut();
        listening.append(&mut watchers);
        *watchers = listening;
    });
}
