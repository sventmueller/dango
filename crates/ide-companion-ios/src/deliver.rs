//! The deliverer (E414): sends the prompts that wait in the outbox, at most a few at a time and one per thread in the
//! order they were sent (E421), again when the app comes to the front, the network comes back or a server answers,
//! and after a failure with a growing wait; what the Mac answers reaches the rows that show.

use std::collections::HashSet;
use std::time::Duration;

use ide_cloud::Cloud;
use ide_companion::deliver::Delivery;
use objc2::MainThreadMarker;
use splat_i18n::t;

use crate::context::with_outbox;
use crate::direct::route::Route;
use crate::outbox::{Deliveries, Entry, Outcome, Watcher};
use crate::remote::{self, Failure};
use crate::{account_check, later, prompts};

mod path_monitor;

/// How long after coming to the front the outbox goes to every server, so those that answer directly are known by then.
const SETTLE: Duration = Duration::from_secs(2);

/// How long until the prompts iCloud may not take yet are looked at again.
const ICLOUD_AGAIN: Duration = Duration::from_secs(5);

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
        path_monitor::start(mtm);
        prompts::sweep_images(mtm);
    }
    later::after(mtm, SETTLE, |mtm| {
        with(mtm, |deliveries| deliveries.decided.set(true));
        prompts::then(mtm, |mtm, _| kick(mtm));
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
    if crate::context::launched_with("-demo") || account_check::holds_back(mtm) {
        return;
    }
    let mut queues = prompts::queues(mtm);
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
    later::after(mtm, ICLOUD_AGAIN, |mtm| {
        with(mtm, |deliveries| deliveries.looking.set(false));
        if !account_check::is_known(mtm) {
            crate::context::with_cloud(mtm, check_account);
        }
        pump(mtm);
    });
}

/// Asks iCloud whose account is signed in, and sends what waits where it is the one it was written for.
pub(crate) fn check_account(cloud: &Cloud) {
    account_check::check(cloud, |mtm, were_held| if were_held { kick(mtm) } else { pump(mtm) });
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
        prompts::settle(&[id.to_owned()]);
    } else if let Some(note) = outcome.note() {
        prompts::note(mtm, id, note);
    }
    let rest = with(mtm, |deliveries| {
        deliveries.deliverer.borrow_mut().answered(id, &outcome)
    })
    .flatten();
    tell(mtm, id, &outcome);
    if let Some(rest) = rest {
        later::after(mtm, rest.wait, move |mtm| {
            let current = with(mtm, |deliveries| deliveries.deliverer.borrow_mut().rested(rest.timer)) == Some(true);
            if current {
                pump(mtm);
            }
        });
    }
    pump(mtm);
}

/// Sends the prompts to the sessions their server tabs have in `sessions` now (C10), and refuses those whose tab a
/// server with a prefix among `answering` no longer lists, which their rows then show.
pub(crate) fn readdress(mtm: MainThreadMarker, sessions: Vec<ide_companion::Session>, answering: HashSet<String>) {
    let first = with_outbox(mtm, |store| !store.deliveries.listed()) == Some(true);
    prompts::then(mtm, move |mtm, _| {
        let why = t("Die Sitzung gibt es auf dem Server nicht mehr.");
        let (changed, closed) = prompts::readdress(mtm, &sessions, &answering, why);
        for id in &closed {
            crate::diag::note(id, "its tab was closed");
            tell(mtm, id, &Outcome::Refused(why.to_owned()));
        }
        if changed {
            kick(mtm);
        } else if first {
            pump(mtm);
        }
    });
}

/// Hands `outcome` of prompt `id` to the watchers, dropping those that no longer listen.
fn tell(mtm: MainThreadMarker, id: &str, outcome: &Outcome) {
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
