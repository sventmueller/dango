//! A look at what the iPhones lack at the servers this Mac is connected to, and what comes of it for the servers, the
//! records in iCloud and the iPhones this Mac knows.

use std::sync::mpsc;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use ide_cloud::{CloudError, Fields, Value};
use ide_companion::{GRANT_FIELD, to_json};
use ide_core::explain::Explained;
use ide_remote::Connection;
use ide_server::Client;
use ide_server::grant::{Enroll, Reachable};

use crate::phones::{Asked, Phones, Standing};
use crate::plan::{self, Answered, Plan};
use crate::records::{Found, Own};

/// How long iCloud may take to answer a look.
pub const LOOK_UP: Duration = Duration::from_secs(20);

/// The way to a server this Mac is connected to, as long as it is.
#[derive(Clone)]
pub enum Way {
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
    /// The way to this Mac's own server over `client`, known by the computer's name `name`.
    pub fn local(client: &Arc<Client>, name: String) -> Way {
        Way::Local(Arc::downgrade(client), name)
    }

    /// The way to the server `own` of a remote host over `connection`.
    pub fn remote(connection: &Arc<Connection>, own: Own) -> Way {
        Way::Remote {
            connection: Arc::downgrade(connection),
            own,
            answered: None,
        }
    }

    /// Whether it leads to the remote server called `name`.
    pub fn leads_to(&self, name: &str) -> bool {
        matches!(self, Way::Remote { own, .. } if own.name == name)
    }

    /// Keeps what its server answered last, if that is among what each server, by its certificate, `answered`.
    pub fn note(&mut self, answered: &[(String, Enroll)]) {
        if let Way::Remote {
            own, answered: last, ..
        } = self
            && let Some((_, wanted)) = answered.iter().find(|(server, _)| *server == own.fingerprint)
        {
            *last = Some(wanted.clone());
        }
    }

    pub fn is_open(&self) -> bool {
        match self {
            Way::Local(client, _) => client.strong_count() > 0,
            Way::Remote { connection, .. } => connection.strong_count() > 0,
        }
    }

    /// Whether `other` is a newer way to the same server.
    pub fn is_replaced_by(&self, other: &Way) -> bool {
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

    /// What the server makes of `wanted`, `None` where no iPhone reaches it; blocks.
    pub fn make(&self, wanted: &Enroll) -> Result<Option<Reachable>, Explained> {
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
                let printed = crate::remote::run(&connection, &script, &to_json(wanted))?;
                Ok(plan::parsed(&printed))
            }
        }
    }
}

/// What hears how a change of a record went.
pub type Saved = Box<dyn FnOnce(Result<(), CloudError>) + Send>;

/// Asks iCloud through `ask` for something about each of `items`, whose record `name` names, and gives the names of
/// the records it did it with within [`LOOK_UP`]; the others it reports as `what`. Blocks.
pub fn settled<T>(items: &[T], name: impl Fn(&T) -> &str, what: &'static str, ask: impl Fn(&T, Saved)) -> Vec<String> {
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
pub struct Outcome {
    /// What iCloud held before it, and when it was read.
    found: Found,
    at: u64,
    /// The devices this Mac's own server let in, with its certificate; `None` while it was not among the servers, as a
    /// first look takes its word alone.
    here: Option<Vec<(String, Vec<String>)>>,
    /// The names and texts of the records to write.
    pub changes: Vec<(String, String)>,
    /// The names of the records to delete.
    pub gone: Vec<String>,
    /// The certificates of servers with a public key that has a device there now.
    enrolled: Vec<(String, String)>,
    /// What came of it for the iPhones.
    told: Answered,
    /// What each server, by its certificate, answered.
    pub answered: Vec<(String, Enroll)>,
}

/// Does at the servers `ways` lead to what the iPhones `found` lack there at `now` and the user lets them have, on the
/// Mac whose own ids start with `mac`; the servers called `removed` are no longer handed on, and `look_up` tells which
/// of the snapshots it gets iCloud holds, or nothing when that cannot be told.
pub fn hand_on(
    ways: &[Way],
    removed: &[String],
    found: Found,
    mut phones: Phones,
    (now, mac): (u64, Option<&str>),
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
    let answers = side_by_side(&plans, |(way, plan)| match plan.asked() {
        Some(wanted) => make(way, &wanted),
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
        if let Err(why) = after.vouch(own, published.as_deref().unwrap_or_default(), mac) {
            ide_core::diag::report("handing the iPhone a server", format!("{}: {}", own.name, why.0));
        }
    }
    outcome.changes = after.changes(&outcome.found.grants);
    outcome.gone = after.gone(&outcome.found.grants);
    outcome
}

/// What has the server at a way do what is wanted of it.
pub type Make<'a> = dyn Fn(&Way, &Enroll) -> Result<Option<Reachable>, Explained> + Sync + 'a;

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
    if let Some(wanted) = plan.asked().filter(|_| made.is_some()) {
        outcome.answered.push((own.fingerprint.clone(), wanted));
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
            .any(|phone| Asked::of(phone) == *asked && phones.standing(phone) == Standing::Unknown)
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
    /// Takes what the look came to into `phones` and those `pending` a question; the iPhone to ask about next at `now`.
    pub fn take_into(&self, phones: &mut Phones, pending: &mut Vec<Asked>, now: u64) -> Option<Asked> {
        if let Some(here) = &self.here {
            phones.first_look(&self.found, here, self.at);
        }
        phones.note(&self.found, &self.enrolled);
        for (phone, since) in &self.told.withdrawn {
            phones.withdraw(phone, *since);
        }
        for asked in &self.told.list {
            phones.list(asked);
        }
        next_question(phones, pending, self, now)
    }

    /// Forgets the answers of the servers whose records are to change and are not among `kept`, so each is asked
    /// again.
    pub fn forget_unkept(&mut self, kept: &[String]) {
        let is_lost = |server: &str| {
            let record = ide_companion::grant_record(server);
            self.changes.iter().any(|(changed, _)| *changed == record) && !kept.contains(&record)
        };
        self.answered.retain(|(server, _)| !is_lost(server));
    }

    /// Those of the `removed` servers that need no other look, now that iCloud `deleted` these records.
    pub fn done_with(&self, mut removed: Vec<String>, deleted: &[String]) -> Vec<String> {
        let left: Vec<String> = (self.gone.iter())
            .filter(|record| !deleted.contains(record))
            .cloned()
            .collect();
        removed.retain(|name| !self.found.hands_on(name, &left));
        removed
    }
}

/// The names and texts of the records `found`; a text counts only from the encrypted field.
pub fn held(found: Result<Vec<(String, Fields)>, CloudError>) -> Result<Vec<(String, Option<String>)>, CloudError> {
    let records = match found {
        Ok(records) => records,
        // Before the first grant the development schema lacks the record type.
        Err(why) if why.is_unknown_item() => Vec::new(),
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
