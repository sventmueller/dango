//! Beginning the work another server gave, once at most however often it is tried: a thread is found again by the key of
//! its tab and gets its text once, an order by its origin. What is to be done is let go of only once the agents' prompts
//! have it on the disk.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_connectors::rights::Marks;
use ide_factory::OrderId;
use ide_factory::options::{Elsewhere, Flow, NewOrder};
use ide_factory::services::OrderServices;
use ide_leitstand::Command;
use ide_leitstand::wire::{Call, Made, NoOrder};
use ide_peering::taken::Entry;
use ide_peering::wire::{Errand, Stage};
use ide_session::{Prompt, Reply};
use ide_thread::actor::Actor;
use ide_thread::{Thread, ThreadId};
use ide_wire::Opening;

use super::standing::of_order;
use super::{FACTORY, change, find, halt, may, place_of};
use crate::hub::Hub;
use crate::linked::name_of;
use crate::linked_book::{InHand, Key, Links, once};
use crate::sessions::{self, Asked};
use crate::tab_calls;
use crate::tabs::opening::NotOpened;

/// How long a factory that still starts is waited for.
const STARTING: Duration = Duration::from_secs(60);
/// How long the factory may take to halt an order.
const HALTING: Duration = Duration::from_secs(5);

/// Why work did not begin.
#[derive(Debug)]
enum NotBegun {
    /// Nobody knows yet whether it did; the next look tries again and finds what there is.
    Unclear,
    Never(String),
}

impl NotBegun {
    fn never(why: impl std::fmt::Display) -> NotBegun {
        NotBegun::Never(why.to_string())
    }
}

/// Begins the work `key`, which the holder of the hand has alone.
pub(super) fn begin(hub: &Hub, key: &Key, _hand: &InHand) {
    let Some(entry) = find(hub, key).filter(Entry::is_unbegun) else {
        return;
    };
    if hub.links().sends_already(key) {
        hand_over(hub.links(), key);
        return;
    }
    let Some(errand) = entry.errand.clone() else { return };
    if !may(hub, &entry) {
        change(hub, key, |entry| entry.stage = Stage::Stopped);
        return;
    }
    let begun = match errand {
        Errand::Start { agent, text, .. } => start(hub, (key, &entry), agent, text),
        Errand::Continue { of, text } => go_on(hub, (key, &entry), &of, text),
        Errand::Order { title, text, .. } => order(hub, (key, &entry), title, text),
    };
    match begun {
        Ok(()) => {}
        Err(NotBegun::Unclear) => ide_core::diag::report("server", "the work of another server did not begin yet"),
        Err(NotBegun::Never(why)) => {
            ide_core::diag::report("beginning the work of another server", why);
            change(hub, key, |entry| entry.stage = Stage::Failed);
        }
    }
    // It may have been disconnected in between, when nothing ran yet that could be stopped.
    if let Some(entry) = find(hub, key).filter(|entry| entry.stage == Stage::Stopped) {
        halt(hub, &entry);
    }
}

fn start(hub: &Hub, (key, entry): (&Key, &Entry), agent: String, text: String) -> Result<(), NotBegun> {
    let (_, place) = place_of(hub, &entry.project).map_err(|why| NotBegun::never(why.reason))?;
    let actor = Actor::linked(&key.0, &name_of(hub, &key.0));
    let opening = Opening::Agent { agent, launch: None };
    let opened = tab_calls::open_in(hub.work(), &place, opening, (None, None), (Some(once(key)), &actor));
    let opened = opened.map_err(|why| match why {
        NotOpened::Unclear(_) => NotBegun::Unclear,
        why => NotBegun::never(why.reason()),
    })?;
    let session = opened.session.ok_or(NotBegun::Unclear)?;
    send(hub, (key, &actor), (&opened.entry.id, session), text)
}

fn go_on(hub: &Hub, (key, entry): (&Key, &Entry), of: &str, text: String) -> Result<(), NotBegun> {
    let gone = || NotBegun::never("the thread to go on with is gone");
    let tab = find(hub, &(key.0.clone(), of.to_owned()))
        .and_then(|earlier| earlier.tab)
        .ok_or_else(gone)?;
    place_of(hub, &entry.project).map_err(|why| NotBegun::never(why.reason))?;
    let actor = Actor::linked(&key.0, &name_of(hub, &key.0));
    let opened = tab_calls::start(hub.work(), &tab, None, &actor);
    let opened = opened.map_err(|why| match why {
        NotOpened::Unclear(_) => NotBegun::Unclear,
        why => NotBegun::never(why.reason()),
    })?;
    let session = opened.session.ok_or(NotBegun::Unclear)?;
    send(hub, (key, &actor), (&tab, session), text)
}

/// Notes that the text of the work `key` is kept for its agent now; whether it was not before, as it goes only then.
fn hand_over(links: &Links, (server, id): &Key) -> bool {
    let Some(mut taken) = links.taken() else { return false };
    let mut had = false;
    let kept = taken.go_on((server, id), |entry| had = entry.errand.take().is_some());
    kept.unwrap_or_else(|error| {
        ide_core::diag::report("keeping the work of another server", error);
        false
    }) && had
}

/// Gives the agent of `session` in `tab` its `text`, once.
fn send(hub: &Hub, (key, actor): (&Key, &Actor), (tab, session): (&str, u64), text: String) -> Result<(), NotBegun> {
    let agent = sessions::agent(hub.agents(), session).ok_or(NotBegun::Unclear)?;
    let thread = agent.thread.id().to_string();
    let noted = hub.links().taken().map(|mut taken| taken.note_thread(&thread, &key.0));
    if !matches!(noted, Some(Ok(()))) {
        return Err(NotBegun::Unclear);
    }
    if let Some(desk) = hub.connectors().desk() {
        desk.threads().add(&thread, Marks::BOTH);
    }
    if !change(hub, key, |entry| entry.tab = Some(tab.to_owned())) {
        return match find(hub, key) {
            Some(entry) if entry.is_unbegun() => Err(NotBegun::Unclear),
            _ => Ok(()),
        };
    }
    let (links, kept) = (Arc::clone(hub.links()), key.clone());
    let note = Box::new(move |_: &Thread| hand_over(&links, &kept));
    match sessions::ask_first(hub.agents(), session, Prompt::new(text), (&once(key), note, actor)) {
        Asked::Reply(reply) if matches!(*reply, Reply::Sent(Ok(_))) => Ok(()),
        Asked::Reply(_) => Err(NotBegun::never("the agent did not take its text")),
        Asked::Gone => Err(NotBegun::never("the thread ended before it got its text")),
        Asked::Unknown => Err(NotBegun::Unclear),
        Asked::NotRun(why) if why.passing => Err(NotBegun::Unclear),
        Asked::NotRun(why) => Err(NotBegun::never(why.reason)),
    }
}

/// Who works on an order of another server in `project`: an agent in its hull, without any connected service.
pub(super) fn worker(hub: &Hub, project: &Path) -> Option<OrderServices> {
    crate::limited::order::without_services(hub, project).filter(|_| hub.factory().may_run())
}

fn order(hub: &Hub, (key, entry): (&Key, &Entry), title: String, text: String) -> Result<(), NotBegun> {
    let (_, place) = place_of(hub, &entry.project).map_err(|why| NotBegun::never(why.reason))?;
    let services = worker(hub, &place.folder).ok_or_else(|| NotBegun::never("no agent fits an order any more"))?;
    let asked = NewOrder {
        title,
        goal: text,
        flow: Flow::Single,
        services: Some(Box::new(services)),
        elsewhere: Some(Box::new(Elsewhere {
            server: key.0.clone(),
            name: name_of(hub, &key.0),
            id: key.1.clone(),
        })),
        ..NewOrder::default()
    };
    let until = Instant::now() + STARTING;
    let made = loop {
        let call = Call::OrderFrom {
            root: place.folder.clone(),
            order: Box::new(asked.clone()),
            once: ThreadId::new().to_string(),
        };
        let made: Option<Made> = hub.factory().ask(call, FACTORY);
        let starts = matches!(
            made,
            None | Some(Made::Nothing {
                why: NoOrder::NoFactory
            })
        );
        if !starts || Instant::now() >= until || find(hub, key).is_none_or(|entry| !entry.is_unbegun()) {
            break made;
        }
        std::thread::sleep(Duration::from_secs(1));
    };
    match made {
        Some(Made::Orders { orders }) => {
            let made = orders
                .into_iter()
                .next()
                .ok_or_else(|| NotBegun::never("no order was made"))?;
            if !change(hub, key, |entry| entry.order = Some(made.id.0.clone())) {
                // It was disconnected while the order was made.
                halt_order(hub, place.folder, &made.id.0);
            }
            Ok(())
        }
        Some(Made::Nothing {
            why: NoOrder::NoFactory,
        })
        | None => Err(NotBegun::Unclear),
        Some(Made::Nothing { why }) => Err(NotBegun::never(format!("{why:?}"))),
    }
}

/// Leaves the order to the user, who goes on with it or ends it; whether it no longer works.
pub(super) fn halt_order(hub: &Hub, root: PathBuf, order: &str) -> bool {
    let call = Call::Command {
        root: root.clone(),
        command: Command::ByHand(OrderId(order.to_owned())),
        once: ThreadId::new().to_string(),
    };
    let refused: Option<Vec<serde_json::Value>> = hub.factory().ask(call, HALTING);
    // One that waits or is over refuses it, as there is nothing to halt.
    let is_halted = refused.is_some_and(|refused| refused.is_empty())
        || of_order(hub, root, order).is_some_and(|stage| stage != Stage::Running);
    if !is_halted {
        ide_core::diag::report(
            "server",
            format!("the order {order} of another server could not be halted"),
        );
    }
    is_halted
}
