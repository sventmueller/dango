//! Handing the iPhones the servers this Mac is connected to (E304): per server, the Mac registers each iPhone the user
//! let in (`phones`, `ask`) by the public key it left in iCloud and leaves in an `Access` record where the server is
//! and which certificate it shows, from which the iPhone takes the server into its list and then reaches it directly
//! over the tailnet, without a pairing code (docs/phase-32.md, E466). An iPhone gets one device per server, so one the
//! user revoked stays revoked.
//!
//! What a server's machine says is taken only for the server this Mac is connected to itself: the Mac names it, pins the
//! certificate, and hands on no address outside the tailnet (E465) and no prefix of another server's ids.

mod ask;
mod phones;
mod plan;
#[cfg(feature = "selftest")]
mod selftest_probe;

use std::cell::{Cell, RefCell};
use std::sync::mpsc;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use ide_cloud::{Cloud, CloudError, Fields, Priority, Value};
use ide_companion::{GRANT_FIELD, GRANT_TYPE, to_json};
use ide_core::explain::Explained;
use ide_core::settings::{Settings, State, StateKey};
use ide_remote::Connection;
use ide_server::Client;
use ide_server::grant::{Enroll, Reachable};

pub(crate) use phones::PHONES;
pub(super) use plan::Own;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;

use crate::context::AppContext;
use crate::leitstand::Back;
use phones::{Asked, Phones};
use plan::{Answered, Found, Plan};

/// How often the Mac looks for iPhones that came, as nothing tells it when one leaves its key.
const LOOK: Duration = Duration::from_secs(2 * 60);
/// How long iCloud may take to say which Macs there are.
const LOOK_UP: Duration = Duration::from_secs(20);

/// The names of the servers the user removed, whose records in iCloud are still to go.
const REMOVED: StateKey<Vec<String>> = StateKey::new("iphoneServersRemoved", Vec::new);

/// The servers this Mac is connected to and the look at what the iPhones lack there.
#[derive(Default)]
pub(crate) struct Looks {
    ways: RefCell<Vec<Way>>,
    running: Cell<bool>,
    /// Something changed while a look ran, so another one follows.
    again: Cell<bool>,
    /// The next look by the clock is due.
    timed: Cell<bool>,
    /// The user is being asked about an iPhone.
    asking: Cell<bool>,
    /// The iPhones the user is still to be asked about, one after the other.
    pending: RefCell<Vec<Asked>>,
}

/// The way to a server this Mac is connected to, as long as it is.
#[derive(Clone)]
enum Way {
    /// This Mac's own server, with the computer's name.
    Local(Weak<Client>, String),
    Remote {
        connection: Weak<Connection>,
        own: Own,
        /// What it answered last over this connection, which it is not asked again each time.
        answered: Option<Enroll>,
    },
}

impl Way {
    fn is_open(&self) -> bool {
        match self {
            Way::Local(client, _) => client.strong_count() > 0,
            Way::Remote { connection, .. } => connection.strong_count() > 0,
        }
    }

    /// Whether `other` is a newer way to the same server.
    fn is_replaced_by(&self, other: &Way) -> bool {
        match (self, other) {
            (Way::Local(..), Way::Local(..)) => true,
            (Way::Remote { own, .. }, Way::Remote { own: newer, .. }) => own.fingerprint == newer.fingerprint,
            _ => false,
        }
    }

    /// The server it leads to; blocks for this Mac's own.
    fn own(&self) -> Option<Own> {
        match self {
            Way::Local(client, name) => Own::here(&*client.upgrade()?, name.clone()),
            Way::Remote { own, .. } => Some(own.clone()),
        }
    }

    /// What the server makes of `wanted`, `None` where nobody in the tailnet reaches it; blocks.
    fn make(&self, wanted: &Enroll) -> Result<Option<Reachable>, Explained> {
        match self {
            Way::Local(client, _) => {
                let Some(client) = client.upgrade() else {
                    return Ok(None);
                };
                ide_server::grant::enroll(&client, wanted).map_err(|error| Explained(error.to_string()))
            }
            Way::Remote {
                connection, answered, ..
            } => {
                let Some(connection) = connection.upgrade().filter(|_| answered.as_ref() != Some(wanted)) else {
                    return Ok(None);
                };
                let script = ide_remote::with_server(r#""$_ide_server" grant"#);
                let printed = super::served::run(&connection, &script, &to_json(wanted))?;
                Ok(plan::parsed(&printed))
            }
        }
    }
}

/// Hands the iPhones this Mac's own server, reached through `client`, known by the computer's name `name`.
pub(super) fn local(cx: &AppContext, client: &Arc<Client>, name: String) {
    reached(cx, Way::Local(Arc::downgrade(client), name));
}

/// Hands the iPhones the server of a remote host, reached through `connection` and known as `own`.
pub(super) fn remote(back: &Back, connection: &Arc<Connection>, own: Own) {
    let way = Way::Remote {
        connection: Arc::downgrade(connection),
        own,
        answered: None,
    };
    let back = back.clone();
    ide_core::main_thread::main_soon(move || {
        back.with(|cx| reached(cx, way));
    });
}

/// Takes `way` for the one to its server and looks what the iPhones lack.
fn reached(cx: &AppContext, way: Way) {
    if !super::entitled() {
        return;
    }
    {
        let mut ways = cx.iphones().ways.borrow_mut();
        ways.retain(|known| known.is_open() && !known.is_replaced_by(&way));
        ways.push(way);
    }
    look(cx);
}

/// Looks now what the iPhones lack at every server this Mac is connected to, and again every [`LOOK`].
pub(super) fn look(cx: &AppContext) {
    let looks = cx.iphones();
    looks.ways.borrow_mut().retain(Way::is_open);
    if looks.ways.borrow().is_empty() {
        return;
    }
    if !looks.timed.replace(true) {
        let back = cx.back();
        ide_core::main_thread::main_after(LOOK, move || {
            back.with(|cx| {
                cx.iphones().timed.set(false);
                look(cx);
            });
        });
    }
    let settings = Settings::load_user();
    // A damaged file knows no iPhones, and its first look would take whoever iCloud names for known.
    if !settings.get(&super::ENABLED) || !settings.problems().is_empty() {
        return;
    }
    if looks.running.replace(true) {
        looks.again.set(true);
        return;
    }
    let (ways, phones, back) = (looks.ways.borrow().clone(), settings.get(&PHONES), cx.back());
    let removed = State::load_user().get(&REMOVED);
    let cloud = Cloud::new(ide_product::ICLOUD_CONTAINER).at(Priority::Control);
    let then = cloud.clone();
    cloud.query(GRANT_TYPE, &[GRANT_FIELD], move |found| {
        let now = seconds();
        let found = match held(found) {
            Ok(records) => Found::of(records, now),
            Err(why) => {
                ide_core::diag::report("reading what the iPhone may reach directly", why);
                return ended(&back, None);
            }
        };
        ide_core::thread::detach_or_run("making a device for the iPhone", move || {
            let look_up = |records: &[String]| published(&then, records);
            let mut outcome = hand_on(&ways, &removed, found, phones, now, &Way::make, look_up);
            let kept = settled(
                &outcome.changes,
                |(record, _)| record,
                "handing the iPhone a server",
                |(record, text), done| then.save_secret(GRANT_TYPE, record, GRANT_FIELD, text, done),
            );
            outcome.forget_unkept(&kept);
            let deleted = settled(
                &outcome.gone,
                String::as_str,
                "taking back a server from the iPhone",
                |record, done| then.delete(record, done),
            );
            let removed = outcome.done_with(removed, &deleted);
            ended(&back, Some((outcome, removed)));
        });
    });
}

/// What hears how a change of a record went.
type Saved = Box<dyn FnOnce(Result<(), CloudError>) + Send>;

/// Asks iCloud through `ask` for something about each of `items`, whose record `name` names, and gives the names of
/// the records it did it with within [`LOOK_UP`]; the others it reports as `what`. Blocks.
fn settled<T>(items: &[T], name: impl Fn(&T) -> &str, what: &'static str, ask: impl Fn(&T, Saved)) -> Vec<String> {
    let (told, heard) = mpsc::channel();
    for item in items {
        let (told, name) = (told.clone(), name(item).to_owned());
        let done = move |done: Result<(), CloudError>| match done {
            Ok(()) => drop(told.send(name)),
            Err(why) => ide_core::diag::report(what, why),
        };
        ask(item, Box::new(done));
    }
    drop(told);
    let until = Instant::now() + LOOK_UP;
    std::iter::from_fn(|| heard.recv_timeout(until.saturating_duration_since(Instant::now())).ok()).collect()
}

/// What a look came to.
struct Outcome {
    /// What iCloud held before it, and when it was read.
    found: Found,
    at: u64,
    /// The devices this Mac's own server let in, with its certificate; `None` while it was not among the servers, as a
    /// first look takes its word alone.
    here: Option<Vec<(String, Vec<String>)>>,
    /// The names and texts of the records to write.
    changes: Vec<(String, String)>,
    /// The names of the records to delete.
    gone: Vec<String>,
    /// The certificates of servers with a public key that has a device there now.
    enrolled: Vec<(String, String)>,
    /// What came of it for the iPhones.
    told: Answered,
    /// What each server, by its certificate, answered.
    answered: Vec<(String, Enroll)>,
}

/// Does at the servers `ways` lead to what the iPhones `found` lack there at `now` and the user lets them have; the
/// servers called `removed` are no longer handed on, and `look_up` tells which of the snapshots it gets iCloud holds, or
/// nothing when that cannot be told.
fn hand_on(
    ways: &[Way],
    removed: &[String],
    found: Found,
    mut phones: Phones,
    now: u64,
    make: &Make<'_>,
    look_up: impl FnOnce(&[String]) -> Option<Vec<String>>,
) -> Outcome {
    let mut servers: Vec<(Own, &Way)> = Vec::new();
    let (local, remote): (Vec<&Way>, Vec<&Way>) = ways.iter().partition(|way| matches!(way, Way::Local(..)));
    for way in local.into_iter().chain(remote) {
        let own = way.own();
        servers.extend(
            own.filter(|own| (servers.iter()).all(|(known, _)| known.fingerprint != own.fingerprint))
                .map(|own| (own, way)),
        );
    }
    let connected: Vec<&Own> = servers.iter().map(|(own, _)| own).collect();
    let live: Vec<(String, Vec<String>)> = (connected.iter())
        .map(|own| (own.fingerprint.clone(), own.devices.clone()))
        .collect();
    let here = (connected.iter().find(|own| own.here)).map(|own| vec![(own.fingerprint.clone(), own.devices.clone())]);
    if let Some(here) = &here {
        phones.first_look(&found, here, now);
    }
    phones.confirm(&live);
    let mut after = found.clone();
    after.remove(removed, &connected);
    after.retire(&connected);
    let mut outcome = Outcome {
        found,
        at: now,
        here,
        changes: Vec::new(),
        gone: Vec::new(),
        enrolled: Vec::new(),
        told: Answered::default(),
        answered: Vec::new(),
    };
    // A server's plan depends on its own record alone, which the others' answers leave as it is.
    let plans: Vec<(&Way, Plan)> = (servers.iter())
        .map(|(own, way)| (*way, plan::plan(&after, &phones, own, now)))
        .collect();
    let answers = side_by_side(&plans, |(way, plan)| match &plan.wanted {
        Some(wanted) => make(way, wanted),
        None => Ok(None),
    });
    for (((own, _), (_, plan)), made) in servers.iter().zip(&plans).zip(answers) {
        let done = made.and_then(|made| carry_out(own, plan, made, &mut after, &mut outcome));
        if let Err(why) = done {
            ide_core::diag::report("making a device for the iPhone", format!("{}: {}", own.name, why.0));
        }
        after.replace_stale(own, &connected);
    }
    let records: Vec<String> = (servers.iter()).filter_map(|(own, _)| after.to_look_up(own)).collect();
    let published = if records.is_empty() {
        Some(Vec::new())
    } else {
        look_up(&records)
    };
    for (own, _) in &servers {
        if published.is_none() && after.to_look_up(own).is_some() {
            continue;
        }
        let mac = ide_ui_companion::host_id();
        if let Err(why) = after.vouch(own, published.as_deref().unwrap_or_default(), mac.as_deref()) {
            ide_core::diag::report("handing the iPhone a server", format!("{}: {}", own.name, why.0));
        }
    }
    outcome.changes = after.changes(&outcome.found.grants);
    outcome.gone = after.gone(&outcome.found.grants);
    outcome
}

/// What has the server at a way do what is wanted of it.
type Make<'a> = dyn Fn(&Way, &Enroll) -> Result<Option<Reachable>, Explained> + Sync + 'a;

/// Runs `run` for each of `items` on a thread of its own, so one that takes long holds up no other, and gives what
/// came of each in their order.
fn side_by_side<T: Sync, R: Send>(items: &[T], run: impl Fn(&T) -> R + Sync) -> Vec<R> {
    std::thread::scope(|scope| {
        let running: Vec<_> = items.iter().map(|item| scope.spawn(|| run(item))).collect();
        (running.into_iter())
            .map(|thread| thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
            .collect()
    })
}

/// Takes what the server `own` `made` of what `plan` wants into `after` and `outcome`.
fn carry_out(
    own: &Own,
    plan: &Plan,
    made: Option<Reachable>,
    after: &mut Found,
    outcome: &mut Outcome,
) -> Result<(), Explained> {
    if let Some(wanted) = plan.wanted.as_ref().filter(|_| made.is_some()) {
        outcome.answered.push((own.fingerprint.clone(), wanted.clone()));
    }
    let told = plan.answered(made.as_ref());
    if let Some(reachable) = &made {
        let here = reachable.enrolled.iter();
        (outcome.enrolled).extend(here.map(|public| (own.fingerprint.clone(), public.clone())));
    }
    outcome.told.withdrawn.extend(told.withdrawn);
    outcome.told.list.extend(told.list);
    plan::take_in(after, own, plan, made)?;
    if after.can_reach(own) {
        outcome.told.ask.extend(told.ask);
    }
    Ok(())
}

/// Which of the snapshots `records` iCloud holds; blocks, and `None` when it does not say.
fn published(cloud: &Cloud, records: &[String]) -> Option<Vec<String>> {
    let (told, heard) = mpsc::channel();
    cloud.fetch_all(records, &[], move |found| {
        let _ = told.send(found.map(|found| found.into_iter().map(|(name, _)| name).collect()));
    });
    match heard.recv_timeout(LOOK_UP).ok()? {
        Ok(names) => Some(names),
        Err(why) => {
            ide_core::diag::report("reading which Macs the iPhone knows", why);
            None
        }
    }
}

/// Takes in what a look came to and the removed servers whose records went, `None` when it could not read iCloud, and
/// asks about an iPhone nobody here knows.
fn ended(back: &Back, outcome: Option<(Outcome, Vec<String>)>) {
    let back = back.clone();
    ide_core::main_thread::main_soon(move || {
        back.with(|cx| {
            let looks = cx.iphones();
            looks.running.set(false);
            if let Some((outcome, removed)) = outcome {
                change_removed(&mut State::load_user(), |names| {
                    names.retain(|name| !removed.contains(name))
                });
                take_in(cx, outcome);
            }
            if looks.again.replace(false) {
                look(cx);
            }
        });
    });
}

fn take_in(cx: &AppContext, outcome: Outcome) {
    let looks = cx.iphones();
    looks.note_answers(&outcome.answered);
    let mut next = None;
    change(cx, |phones| {
        if let Some(here) = &outcome.here {
            phones.first_look(&outcome.found, here, outcome.at);
        }
        phones.note(&outcome.found, &outcome.enrolled);
        for (phone, since) in &outcome.told.withdrawn {
            phones.withdraw(phone, *since);
        }
        for asked in &outcome.told.list {
            phones.list(asked);
        }
        let mut pending = looks.pending.borrow_mut();
        next = next_question(phones, &mut pending, &outcome, seconds());
    });
    if let Some(asked) = next {
        ask::ask(cx, asked);
    }
}

/// The iPhone to ask about next at `now`, of those `pending` and those `outcome` adds, which all stay pending until
/// they are answered or their key is gone; `None` while the user is left alone after a no, when the settings list them.
fn next_question(phones: &mut Phones, pending: &mut Vec<Asked>, outcome: &Outcome, now: u64) -> Option<Asked> {
    for asked in &outcome.told.ask {
        if !pending.contains(asked) {
            pending.push(asked.clone());
        }
    }
    pending.retain(|asked| {
        (outcome.found.phones.iter())
            .any(|phone| Asked::of(phone) == *asked && phones.standing(phone) == phones::Standing::Unknown)
    });
    if phones.is_quiet(now) {
        for asked in pending.iter() {
            phones.list(asked);
        }
        return None;
    }
    pending.first().cloned()
}

impl Outcome {
    /// Forgets the answers of the servers whose records are to change and are not among `kept`, so each is asked
    /// again.
    fn forget_unkept(&mut self, kept: &[String]) {
        let is_lost = |server: &str| {
            let record = ide_companion::grant_record(server);
            self.changes.iter().any(|(changed, _)| *changed == record) && !kept.contains(&record)
        };
        self.answered.retain(|(server, _)| !is_lost(server));
    }

    /// Those of the `removed` servers that need no other look, now that iCloud `deleted` these records.
    fn done_with(&self, mut removed: Vec<String>, deleted: &[String]) -> Vec<String> {
        let left: Vec<String> = (self.gone.iter())
            .filter(|record| !deleted.contains(record))
            .cloned()
            .collect();
        removed.retain(|name| !self.found.hands_on(name, &left));
        removed
    }
}

impl Looks {
    fn note_answers(&self, answered: &[(String, Enroll)]) {
        for way in self.ways.borrow_mut().iter_mut() {
            if let Way::Remote {
                own, answered: last, ..
            } = way
                && let Some((_, wanted)) = answered.iter().find(|(server, _)| *server == own.fingerprint)
            {
                *last = Some(wanted.clone());
            }
        }
    }
}

/// Keeps what `change` makes of the iPhones this Mac knows, and shows it in the settings.
fn change(cx: &AppContext, change: impl FnOnce(&mut Phones)) {
    let mut settings = Settings::load_user();
    let before = settings.get(&PHONES);
    let mut phones = before.clone();
    change(&mut phones);
    if phones == before {
        return;
    }
    if let Err(error) = settings.set(&PHONES, &phones) {
        ide_core::diag::report("keeping which iPhones may connect", error);
    }
    crate::server_link::network::show(cx);
}

/// The id, the name and the start of the key of each iPhone the user refused, for the settings.
pub(crate) fn refused() -> Vec<(String, String, String)> {
    Settings::load_user().get(&PHONES).refused()
}

/// Lets the iPhone `phone` in, which the settings list as refused.
pub(crate) fn allow(cx: &AppContext, phone: &str) {
    change(cx, |phones| phones.allow(phone, seconds()));
    look(cx);
}

/// The user removed the server called `name`, which no iPhone is handed any longer unless this Mac is still connected
/// to it.
pub(crate) fn removed(cx: &AppContext, name: &str) {
    if !super::entitled() {
        return;
    }
    change_removed(&mut State::load_user(), |names| {
        if !names.iter().any(|known| known == name) {
            names.push(name.to_owned());
        }
    });
    look(cx);
}

/// Keeps what `change` makes of the removed servers whose records are still to go, also over a restart.
fn change_removed(state: &mut State, change: impl FnOnce(&mut Vec<String>)) {
    let before = state.get(&REMOVED);
    let mut names = before.clone();
    change(&mut names);
    if names != before
        && let Err(error) = state.set(&REMOVED, &names)
    {
        ide_core::diag::report("keeping which servers no iPhone is handed", error);
    }
}

/// The server called `name` is gone from its machine, so no way leads to it, and no iPhone is handed it any longer.
pub(crate) fn uninstalled(cx: &AppContext, name: &str) {
    let leads_there = |way: &Way| matches!(way, Way::Remote { own, .. } if own.name == name);
    cx.iphones().ways.borrow_mut().retain(|way| !leads_there(way));
    removed(cx, name);
}

/// The user took the access of `device` at this Mac's server; the settings list the iPhone it belongs to as refused.
pub(crate) fn revoked(cx: &AppContext, device: &str) {
    change(cx, |phones| phones.revoked(device));
}

/// Seconds since 1970.
fn seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// The names and texts of the records `found`; a text counts only from the encrypted field.
fn held(found: Result<Vec<(String, Fields)>, CloudError>) -> Result<Vec<(String, Option<String>)>, CloudError> {
    let records = match found {
        Ok(records) => records,
        // Before the first grant the development schema lacks the record type.
        Err(why) if why.description().contains("record type") => Vec::new(),
        Err(why) => return Err(why),
    };
    let sealed = |fields: Fields| {
        fields.into_iter().find_map(|(key, value)| match value {
            Value::Private { text, sealed: true } if key == GRANT_FIELD => Some(text),
            _ => None,
        })
    };
    Ok((records.into_iter())
        .map(|(name, fields)| (name, sealed(fields)))
        .collect())
}

#[cfg(test)]
mod tests;
