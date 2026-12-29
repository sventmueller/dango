//! The file of a server's connections, without any secret, and the last uses of each.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};

use ide_core::atomic_write;
use serde::{Deserialize, Serialize};

use crate::recipe::{Action, Class, Cost, Recipe, SignIn, find};
use crate::rights::Setting;
use crate::signin::Target;
use crate::wire::{Database, Ended, Kind, Listed, Mailbox, Program, State, Used};

/// How many uses of a connection are kept.
const USES: usize = 500;
/// The declined uses kept of a connection.
const DECLINED: usize = 100;

/// How many calls a connection whose service charges for each may make within [`DAY`].
pub const DAY_CALLS: usize = 500;
/// In seconds; any 24 hours, so that no midnight allows twice as many at once.
const DAY: u64 = 24 * 60 * 60;

// What is no longer kept could not be counted.
const _: () = assert!(DAY_CALLS <= USES);

/// A connected service.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Connection {
    pub id: String,
    pub name: String,
    /// Its address, or the command of a program.
    pub address: String,
    #[serde(default)]
    pub kind: Kind,
    #[serde(default)]
    pub program: Option<Program>,
    #[serde(default)]
    pub mail: Option<Mailbox>,
    #[serde(default)]
    pub database: Option<Database>,
    #[serde(default)]
    pub recipe: Option<String>,
    pub sign_in: SignIn,
    /// Who signs the user in there, for a sign-in through the browser.
    #[serde(default)]
    pub target: Option<Target>,
    /// The mark of the sign-in, new with each, as it may be another account.
    pub account: String,
    /// The projects it is for; none for every one the user trusts.
    #[serde(default)]
    pub projects: Option<Vec<PathBuf>>,
    pub actions: Vec<Action>,
    #[serde(default)]
    pub settings: BTreeMap<String, Setting>,
    pub state: State,
}

impl Connection {
    pub fn recipe(&self) -> Option<&'static Recipe> {
        find(self.recipe.as_deref()?)
    }

    /// Whether the service charges for every call.
    pub fn charges(&self) -> bool {
        self.recipe().is_some_and(|recipe| recipe.cost == Cost::Call)
    }

    /// Whether agents in `project` may use it at all.
    pub fn is_for(&self, project: &Path) -> bool {
        (self.projects.as_ref()).is_none_or(|projects| projects.iter().any(|folder| folder == project))
    }

    /// How the user set `action`. Where every program of theirs can read the sign-in, as on a machine without a
    /// keychain, what does more than read is off until they switch it on. A changing action that takes a statement
    /// cannot be said to read alone, as the next statement is another.
    pub fn setting(&self, action: &Action) -> Setting {
        let set = self.settings.get(&action.name).copied();
        let cannot = action.class != Class::Read && action.takes_statement();
        let set = set.map(|set| {
            if set == Setting::Reads && cannot {
                Setting::Usual
            } else {
                set
            }
        });
        let is_open = cfg!(target_vendor = "apple") || action.class == Class::Read;
        set.unwrap_or(if is_open { Setting::Usual } else { Setting::Off })
    }

    pub fn listed(&self) -> Listed {
        Listed {
            id: self.id.clone(),
            name: self.name.clone(),
            address: self.address.clone(),
            kind: self.kind.clone(),
            recipe: self.recipe.clone(),
            checked: self.recipe().is_some_and(|recipe| recipe.checked),
            state: self.state.clone(),
            projects: self.projects.clone(),
            hold: None,
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Kept {
    #[serde(default)]
    connections: Vec<Connection>,
}

/// The connections of a server; every change is on the disk before it counts.
pub(crate) struct Book {
    folder: PathBuf,
    kept: Vec<Connection>,
}

impl Book {
    pub(crate) fn open(folder: PathBuf) -> std::io::Result<Book> {
        let kept: Kept = atomic_write::read_json(&folder.join("connections.json"))?.unwrap_or_default();
        Ok(Book {
            folder,
            kept: kept.connections,
        })
    }

    pub(crate) fn all(&self) -> &[Connection] {
        &self.kept
    }

    pub(crate) fn get(&self, id: &str) -> Option<&Connection> {
        self.kept.iter().find(|connection| connection.id == id)
    }

    /// Adds `connection` or takes it in place of the one with its id.
    pub(crate) fn put(&mut self, connection: Connection) -> std::io::Result<()> {
        let mut next = self.kept.clone();
        match next.iter_mut().find(|kept| kept.id == connection.id) {
            Some(kept) => *kept = connection,
            None => next.push(connection),
        }
        self.write(next)
    }

    pub(crate) fn remove(&mut self, id: &str) -> std::io::Result<()> {
        let next = self.kept.iter().filter(|kept| kept.id != id).cloned().collect();
        self.write(next)?;
        atomic_write::remove(&self.uses_file(id))
    }

    fn write(&mut self, next: Vec<Connection>) -> std::io::Result<()> {
        let kept = Kept { connections: next };
        atomic_write::write_json(&self.folder.join("connections.json"), &kept)?;
        self.kept = kept.connections;
        Ok(())
    }

    /// The file of a connection's uses; its id is one this crate made.
    fn uses_file(&self, id: &str) -> PathBuf {
        self.folder.join(format!("uses-{id}.json"))
    }

    pub(crate) fn uses(&self, id: &str) -> std::io::Result<VecDeque<Used>> {
        Ok(atomic_write::read_json(&self.uses_file(id))?.unwrap_or_default())
    }

    pub(crate) fn note(&self, id: &str, used: Used) -> std::io::Result<()> {
        let mut uses = self.uses(id)?;
        add(&mut uses, used);
        atomic_write::write_json(&self.uses_file(id), &uses)
    }

    /// Notes `used` before it is sent; none is noted and the answer is no where the day's calls are used up.
    pub(crate) fn count(&self, id: &str, used: Used) -> std::io::Result<bool> {
        let mut uses = self.uses(id)?;
        let recent = uses
            .iter()
            .filter(|one| is_sent(one) && one.at.saturating_add(DAY) > used.at);
        let recent = recent.count();
        if recent >= DAY_CALLS {
            return Ok(false);
        }
        add(&mut uses, used);
        atomic_write::write_json(&self.uses_file(id), &uses)?;
        Ok(true)
    }

    /// Notes how the use that [`Self::count`] noted as `counted` ended.
    pub(crate) fn settle(&self, id: &str, counted: &Used, ended: Ended) -> std::io::Result<()> {
        let mut uses = self.uses(id)?;
        if let Some(kept) = uses.iter_mut().find(|kept| *kept == counted) {
            kept.ended = ended;
        }
        atomic_write::write_json(&self.uses_file(id), &uses)
    }
}

fn is_sent(used: &Used) -> bool {
    used.ended != Ended::Declined
}

/// Adds `used` and drops the oldest by time rather than by place: after the clock was set, another could still count.
/// The declined ones have a limit of their own, so that they push out none that counts for the day.
fn add(uses: &mut VecDeque<Used>, used: Used) {
    let sent = is_sent(&used);
    let most = if sent { USES } else { DECLINED };
    uses.push_front(used);
    while uses.iter().filter(|one| is_sent(one) == sent).count() > most {
        let alike = uses.iter().enumerate().rev().filter(|(_, one)| is_sent(one) == sent);
        let oldest = alike.min_by_key(|(_, one)| one.at);
        let Some((at, _)) = oldest else { return };
        uses.remove(at);
    }
}

#[cfg(test)]
mod tests {
    use ide_core::testing::scratch;

    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn used(at: u64) -> Used {
        Used {
            at,
            project: "/p".into(),
            by: "Thread 1".into(),
            action: "search".into(),
            target: None,
            ended: Ended::Unclear,
        }
    }

    #[test]
    fn the_calls_of_any_day_are_counted_though_more_were_noted_and_the_clock_was_set() {
        let folder = scratch("book-day");
        let book = Book::open(folder.path().into()).unwrap();
        book.note("c", used(NOW - DAY)).unwrap();
        for _ in 1..DAY_CALLS {
            assert!(book.count("c", used(NOW)).unwrap());
        }
        // The clock stood wrong for a while, so an old use lies before the recent ones.
        book.note("c", used(5)).unwrap();
        assert!(book.count("c", used(NOW)).unwrap());
        assert!(!book.count("c", used(NOW)).unwrap());
        assert!(!book.count("c", used(NOW + DAY - 1)).unwrap());
        assert!(book.count("c", used(NOW + DAY)).unwrap());
        assert_eq!(book.uses("c").unwrap().len(), USES);
    }

    #[test]
    fn declined_uses_neither_count_for_the_day_nor_push_out_those_that_do() {
        let folder = scratch("book-declined");
        let book = Book::open(folder.path().into()).unwrap();
        let declined = Used {
            ended: Ended::Declined,
            ..used(NOW)
        };
        book.note("c", declined.clone()).unwrap();
        for _ in 0..DAY_CALLS {
            assert!(book.count("c", used(NOW)).unwrap());
        }
        for _ in 0..=DECLINED {
            book.note("c", declined.clone()).unwrap();
        }
        assert!(!book.count("c", used(NOW)).unwrap());
        assert_eq!(book.uses("c").unwrap().len(), USES + DECLINED);
    }

    #[test]
    fn uses_that_cannot_be_read_are_not_taken_for_none() {
        let folder = scratch("book-damaged");
        let book = Book::open(folder.path().into()).unwrap();
        std::fs::write(folder.path().join("uses-c.json"), "[{").unwrap();
        assert!(book.count("c", used(NOW)).is_err());
    }
}
