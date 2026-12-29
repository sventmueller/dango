//! Work that another server gives this one (E637, E638, E645): written down under the other server's id before anything
//! happens, asked about in a [card](super::cards), begun once at most and told of by its state alone.

mod begin;
mod standing;

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ide_peering::taken::{Arrival, Entry, Taken};
use ide_peering::wire::{Claim, Errand, Right, Stage, Standing, TOO_MUCH};
use ide_server_cloud::catalogue;
use ide_session::Command;
use ide_thread::actor::{self, Actor};
use ide_wire::capability::SERVERS;
use ide_wire::{Refusal, refusal};
use splat_i18n::t;

use super::cards::{self, Card, Said};
use super::talk::not_allowed;
use super::{granted, name_of, still_may};
use crate::hub::Hub;
use crate::linked_book::{InHand, Key, once};
use crate::net::devices::now;
use crate::sessions::{self, Asked};
use crate::tabs::Workspace;
use crate::tabs::place::{self, Place};

/// How long the factory may take to answer.
const FACTORY: Duration = Duration::from_secs(60);
/// The longest id another server may give its work.
const LONGEST_ID: usize = 64;
/// The longest title of an order and the longest name somebody is claimed to have.
const LONGEST_TITLE: usize = 200;

/// Reads the work of other servers from `file`, ends that of servers this one is no longer connected with and goes on
/// with what the user agreed to before the server ended.
pub(super) fn start(hub: &Arc<Hub>, file: &Path) {
    cards::clear(hub);
    let taken = match Taken::open(file.to_owned()) {
        Ok(taken) => taken,
        // Without what was begun before, the same work could begin again.
        Err(error) => return ide_core::diag::report("reading the work of other servers", error),
    };
    let entries = taken.all().to_vec();
    drop(hub.links().taken.set(std::sync::Mutex::new(taken)));
    let is_linked = |server: &str| hub.network().directory().get(server).is_some();
    for entry in entries.iter().filter(|entry| !entry.stage.is_over()) {
        if !is_linked(&entry.server) {
            for why in part(hub, &entry.server) {
                ide_core::diag::report("ending the work of another server", why);
            }
        } else if entry.is_unbegun() {
            go_on(hub, (entry.server.clone(), entry.id.clone()));
        }
    }
}

fn no_book() -> Refusal {
    crate::calls::no_addon(SERVERS)
}

fn unkept(error: &io::Error) -> Refusal {
    ide_core::diag::report("keeping the work of another server", error);
    Refusal::coded(
        refusal::FAILED,
        "the server could not write it down, so nothing was done",
    )
}

fn find(hub: &Hub, (server, id): &Key) -> Option<Entry> {
    hub.links().taken()?.get(server, id).cloned()
}

/// Changes the open work `key` by `change`; false where it is over or the change could not be written down.
fn change(hub: &Hub, (server, id): &Key, change: impl FnOnce(&mut Entry)) -> bool {
    let Some(mut taken) = hub.links().taken() else {
        return false;
    };
    taken.go_on((server, id), change).unwrap_or_else(|error| {
        ide_core::diag::report("keeping the work of another server", error);
        false
    })
}

/// A project the other server gives work for, with what it is asked about.
struct Wanted {
    project: String,
    card: Card,
}

/// Takes the work `id` of `server`, or tells how it stands where it came before.
pub(super) fn take(
    hub: &Arc<Hub>,
    server: &str,
    claim: Option<&Claim>,
    (id, errand): (&str, &Errand),
) -> Result<Standing, Refusal> {
    let malformed = |why: &str| Refusal::coded(refusal::MALFORMED, why);
    if id.is_empty() || id.len() > LONGEST_ID || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(malformed("not an id"));
    }
    let key: Key = (server.to_owned(), id.to_owned());
    if hub.links().taken().ok_or_else(no_book)?.get(server, id).is_some() {
        return standing::look(hub, &key);
    }
    let wanted = wanted(hub, server, claim, errand)?;
    let automation = claim.is_some_and(|claim| claim.automation);
    let unasked = automation
        && matches!(errand, Errand::Order { .. })
        && granted(hub, server, &Right::Orders, claim)?.contains(&wanted.project);
    let by: String = claim
        .map_or("", |claim| claim.by.as_str())
        .chars()
        .take(LONGEST_TITLE)
        .collect();
    let project = wanted.project.clone();
    ide_core::diag::report(
        "server",
        format!("the server {server} gives the work {id} for {project}, which it says is for {by:?}"),
    );
    let entry = Entry::new((server, id), now(), &project, &by, errand.clone());
    let busy = || Refusal::coded(refusal::BUSY, "the same work is arriving already");
    let hand = hub.links().take_in_hand(&key).ok_or_else(busy)?;
    let arrived = hub.links().taken().ok_or_else(no_book)?.arrive(entry);
    match arrived.map_err(|error| unkept(&error))? {
        Arrival::New => {}
        Arrival::Known(standing) => return Ok(standing),
        Arrival::TooMuch => {
            let why = "too much waits for the user there, or it gave all the orders it may give in a day";
            return Err(Refusal::coded(TOO_MUCH, why));
        }
    }
    let stage = if unasked && change(hub, &key, |entry| entry.stage = Stage::Running) {
        Stage::Running
    } else {
        Stage::Asked
    };
    let (weak, asked) = (Arc::downgrade(hub), key.clone());
    let work = move || {
        if stage == Stage::Running {
            if let Some(hub) = weak.upgrade() {
                begin::begin(&hub, &asked, &hand);
            }
        } else {
            decide(&weak, &asked, wanted.card, &hand);
        }
    };
    if let Err(unstarted) = ide_core::thread::detach("server-linked-work", work) {
        ide_core::diag::report("asking for another server", unstarted.error);
        change(hub, &key, |entry| entry.stage = Stage::Lapsed);
        return Err(Refusal::coded(refusal::BUSY, "the server cannot ask the user now"));
    }
    Ok(Standing {
        id: id.to_owned(),
        stage,
    })
}

/// Asks the user and begins once they agreed.
fn decide(hub: &std::sync::Weak<Hub>, key: &Key, card: Card, hand: &InHand) {
    let Some(name) = hub.upgrade().map(|hub| name_of(&hub, &key.0)) else {
        return;
    };
    let is_wanted = |hub: &Hub| find(hub, key).is_some_and(|entry| entry.stage == Stage::Asked && may(hub, &entry));
    let said = cards::ask(hub, (&key.0, &name), card, &is_wanted);
    let Some(hub) = hub.upgrade() else { return };
    let stage = match said {
        Said::Once | Said::Always => Stage::Running,
        Said::No => Stage::Refused,
        Said::Lapsed => Stage::Lapsed,
    };
    if change(&hub, key, |entry| entry.stage = stage) && stage == Stage::Running {
        begin::begin(&hub, key, hand);
    }
}

/// Whether its server may still give work to the project of `entry`.
fn may(hub: &Hub, entry: &Entry) -> bool {
    still_may(hub, &entry.server, (&Right::Work, None), &entry.project)
}

/// Begins the work `key`, which the user agreed to, on a thread of its own unless one has it in hand.
fn go_on(hub: &Arc<Hub>, key: Key) {
    let Some(hand) = hub.links().take_in_hand(&key) else {
        return;
    };
    let weak = Arc::downgrade(hub);
    let work = move || {
        if let Some(hub) = weak.upgrade() {
            begin::begin(&hub, &key, &hand);
        }
    };
    if let Err(unstarted) = ide_core::thread::detach("server-linked-work", work) {
        ide_core::diag::report("beginning the work of another server", unstarted.error);
    }
}

/// How the work `id` of `server` stands; an id nobody knows is never taken from then on.
pub(super) fn look(hub: &Arc<Hub>, server: &str, id: &str) -> Result<Standing, Refusal> {
    if id.is_empty() || id.len() > LONGEST_ID {
        return Err(Refusal::coded(refusal::MALFORMED, "not an id"));
    }
    standing::look(hub, &(server.to_owned(), id.to_owned()))
}

/// Ends the open work of `server`, which was disconnected: what waits for the user goes, what runs halts and waits for
/// them. What could not be finished, in words for the user.
pub(super) fn part(hub: &Hub, server: &str) -> Vec<String> {
    let open = hub.links().taken().map(|mut taken| taken.part(server));
    let Some(open) = open.filter(|open| !open.is_empty()) else {
        return Vec::new();
    };
    // Each may have to wait for its answer.
    let still_running = std::thread::scope(|scope| {
        let halted: Vec<_> = open.iter().map(|entry| scope.spawn(|| halt(hub, entry))).collect();
        let ended = halted.into_iter().map(std::thread::ScopedJoinHandle::join);
        ended.filter(|halted| !matches!(halted, Ok(true))).count()
    });
    let mut unfinished = Vec::new();
    if still_running > 0 {
        let why = t("Hier läuft vielleicht noch Arbeit des anderen Servers. Halte sie selbst an.");
        unfinished.push(why.to_owned());
    }
    // Only now, as what runs has to halt also where the disk takes nothing.
    if let Some(Err(error)) = hub.links().taken().map(|taken| taken.keep()) {
        unfinished.push(error.to_string());
    }
    unfinished
}

/// Stops what the work `entry` runs; whether nothing of it runs any more.
fn halt(hub: &Hub, entry: &Entry) -> bool {
    let session = entry.tab.as_ref().and_then(|tab| hub.tabs().tab(tab)?.1.session);
    let has_stopped = session.is_none_or(|session| {
        // Its text may wait behind the turn that is stopped now, and would go next.
        let once = once(&(entry.server.clone(), entry.id.clone()));
        hub.agents().take_back(session, &once);
        let by = Actor::of(actor::SERVER);
        let asked = sessions::ask_command(hub.agents(), session, Command::StopTurn, &by);
        matches!(asked, Asked::Reply(_) | Asked::Gone)
    });
    if !has_stopped {
        ide_core::diag::report("server", "the thread of another server could not be stopped");
    }
    let folder = hub.tabs().find(&entry.project).map(|workspace| workspace.folder);
    let is_halted = match (&entry.order, folder) {
        (Some(order), Some(root)) => begin::halt_order(hub, root, order),
        _ => true,
    };
    has_stopped && is_halted
}

/// What `errand` of `server` needs here and what the user is asked about it, or why it is not taken.
fn wanted(hub: &Hub, server: &str, claim: Option<&Claim>, errand: &Errand) -> Result<Wanted, Refusal> {
    let allowed = granted(hub, server, &Right::Work, claim)?;
    let (project, tab) = match errand {
        Errand::Start { project, .. } | Errand::Order { project, .. } => (project.clone(), None),
        Errand::Continue { of, .. } => {
            let gone = || Refusal::coded(refusal::GONE, "there is no such thread to go on with");
            let earlier = find(hub, &(server.to_owned(), of.clone())).ok_or_else(gone)?;
            let tab = earlier
                .tab
                .as_ref()
                .and_then(|tab| hub.tabs().tab(tab))
                .ok_or_else(gone)?;
            (earlier.project, Some(tab.1))
        }
    };
    if !allowed.contains(&project) {
        return Err(not_allowed(
            "the user did not allow this server to give work to this project",
        ));
    }
    let (workspace, place) = place_of(hub, &project)?;
    let refused = |why: &str| Err(Refusal::coded(refusal::FAILED, why));
    let text = match errand {
        Errand::Start { text, .. } | Errand::Continue { text, .. } | Errand::Order { text, .. } => text,
    };
    if text.trim().is_empty() || text.chars().count() > cards::MOST {
        return refused("the text is empty or longer than the user can be asked about; give at most 20000 characters");
    }
    if !cards::is_readable(text) {
        return refused("the text has hidden characters, which the user could not see");
    }
    let (name, at) = (name_of(hub, server), cards::plain(&workspace.name));
    let (agent, title, detail, command) = match errand {
        Errand::Start { agent, .. } => {
            if catalogue::agent(agent).is_none() {
                return refused("this server has no such agent");
            }
            let title = cards::starts(&name, &catalogue::name(agent), &at);
            (agent.clone(), title, cards::thread_detail(), text.clone())
        }
        Errand::Continue { .. } => {
            let (thread, agent) = tab.map(|tab| (tab.title, tab.agent)).unwrap_or_default();
            let title = cards::goes_on(&name, &cards::plain(&thread), &at);
            (agent.unwrap_or_default(), title, cards::thread_detail(), text.clone())
        }
        Errand::Order { title, .. } => {
            if title.trim().is_empty() || title.chars().count() > LONGEST_TITLE || cards::plain(title).is_empty() {
                return refused("the title is empty or too long");
            }
            if title.chars().any(char::is_control) || !cards::is_readable(title) {
                return refused("the title has hidden characters, which the user could not see");
            }
            let Some(worker) = begin::worker(hub, &place.folder) else {
                return refused("this server has no agent and model for orders of other servers");
            };
            let command = format!("{title}\n\n{text}");
            (worker.agent, cards::orders(&name, &at), cards::order_detail(), command)
        }
    };
    Ok(Wanted {
        card: Card {
            folder: place.folder.clone(),
            agent,
            tool: "work_on_server",
            title,
            detail: detail.to_owned(),
            command,
            always: None,
        },
        project,
    })
}

/// The project `id` of this server, where new work may start.
pub(in crate::linked) fn place_of(hub: &Hub, id: &str) -> Result<(Workspace, Place), Refusal> {
    let gone = || Refusal::coded(refusal::GONE, "there is no such project on this server any more");
    let own = super::projects_of(hub).into_iter().find(|own| own.id == id);
    let workspace = own.ok_or_else(gone)?;
    let place = place::place_of(&workspace).map_err(|why: &str| Refusal::coded(refusal::FAILED, why))?;
    if place.runs() {
        Ok((workspace, place))
    } else {
        let why = "the user does not trust this folder there yet";
        Err(Refusal::coded(refusal::UNTRUSTED, why))
    }
}
