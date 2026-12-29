//! The work this server took on for others, under the ids they gave it. An id is written down before anything is asked
//! or started for it, so the same one never starts anything twice, whenever either side broke off.

use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;

use ide_core::atomic_write;
use serde::{Deserialize, Serialize};

use crate::wire::{Errand, Stage, Standing};

/// How many of one server are remembered; the oldest that are over leave first.
const MOST: usize = 500;
/// How many ids of one server are remembered that it asked about and that never came.
const MOST_MISSING: usize = 200;
/// How many of one server may wait for the user at once.
pub const MOST_ASKED: usize = 5;
/// How many work orders one server may give within [`DAY`].
pub const MOST_ORDERS: usize = 5;
/// In seconds; also how long after it was looked for a message may still arrive.
pub const DAY: u64 = 24 * 60 * 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub server: String,
    pub id: String,
    /// In seconds since 1970.
    pub at: u64,
    /// The id of the workspace; empty for one that never came.
    #[serde(default)]
    pub project: String,
    /// Who the other server says it is for.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
    #[serde(default)]
    pub is_order: bool,
    pub stage: Stage,
    /// The tab of the thread it is done in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<String>,
    /// The work order it became.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<String>,
    /// What is to be done, until its text is handed over for good or it is over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errand: Option<Errand>,
}

impl Entry {
    /// Work that just came and that nobody agreed to.
    pub fn new((server, id): (&str, &str), at: u64, project: &str, by: &str, errand: Errand) -> Entry {
        Entry {
            server: server.to_owned(),
            id: id.to_owned(),
            at,
            project: project.to_owned(),
            by: by.to_owned(),
            is_order: matches!(errand, Errand::Order { .. }),
            stage: Stage::Asked,
            tab: None,
            order: None,
            errand: Some(errand),
        }
    }

    pub fn standing(&self) -> Standing {
        Standing {
            id: self.id.clone(),
            stage: self.stage,
        }
    }

    /// The user agreed, and what is to be done was not handed over, though its tab may be there already.
    pub fn is_unbegun(&self) -> bool {
        self.stage == Stage::Running && self.errand.is_some()
    }
}

/// How the arrival of work ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Arrival {
    New,
    /// It came before.
    Known(Standing),
    /// The server has too much waiting for the user or gave too many orders today.
    TooMuch,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Kept {
    #[serde(default)]
    work: Vec<Entry>,
    /// Which server's work each thread goes back to, by the thread's id, also one that took over from another.
    #[serde(default)]
    threads: BTreeMap<String, String>,
    /// When each server gave its orders of the last [`DAY`], whatever became of them.
    #[serde(default)]
    orders: BTreeMap<String, Vec<u64>>,
}

impl Kept {
    /// Lets go of what is to be done where that is settled.
    fn tidy(&mut self) {
        for entry in &mut self.work {
            if entry.stage.is_over() || entry.order.is_some() {
                entry.errand = None;
            }
        }
    }

    /// Adds `entry` and lets go of the oldest of its server that are over, beyond as many as are remembered.
    fn add(&mut self, entry: Entry) {
        let server = entry.server.clone();
        self.work.push(entry);
        let is_its = |entry: &Entry| entry.server == server && entry.stage != Stage::Missing;
        while self.work.iter().filter(|entry| is_its(entry)).count() > MOST {
            let mut work = self.work.iter();
            let Some(oldest) = work.position(|entry| is_its(entry) && entry.stage.is_over()) else {
                return;
            };
            self.work.remove(oldest);
        }
    }
}

/// Every change is on the disk before it counts, but that of [`Taken::part`].
pub struct Taken {
    file: PathBuf,
    kept: Kept,
}

impl Taken {
    /// What is kept in `file`; what waited for the user as the server ended waits no longer.
    pub fn open(file: PathBuf) -> io::Result<Taken> {
        let kept: Kept = atomic_write::read_json(&file)?.unwrap_or_default();
        let mut taken = Taken { file, kept };
        if taken.kept.work.iter().any(|entry| entry.stage == Stage::Asked) {
            taken.change(|kept| {
                for entry in &mut kept.work {
                    if entry.stage == Stage::Asked {
                        entry.stage = Stage::Lapsed;
                    }
                }
            })?;
        }
        Ok(taken)
    }

    fn change(&mut self, change: impl FnOnce(&mut Kept)) -> io::Result<()> {
        let mut next = self.kept.clone();
        change(&mut next);
        next.tidy();
        atomic_write::write_json(&self.file, &next)?;
        self.kept = next;
        Ok(())
    }

    pub fn get(&self, server: &str, id: &str) -> Option<&Entry> {
        (self.kept.work.iter()).find(|entry| entry.server == server && entry.id == id)
    }

    pub fn all(&self) -> &[Entry] {
        &self.kept.work
    }

    /// Takes `entry` in, unless its id came before.
    pub fn arrive(&mut self, entry: Entry) -> io::Result<Arrival> {
        if let Some(known) = self.get(&entry.server, &entry.id) {
            return Ok(Arrival::Known(known.standing()));
        }
        let is_asked = |known: &&Entry| known.server == entry.server && known.stage == Stage::Asked;
        let asked = self.kept.work.iter().filter(is_asked).count();
        let now = entry.at;
        let is_today = |at: &u64| at.saturating_add(DAY) > now;
        let orders = self.kept.orders.get(&entry.server);
        let today = orders.map_or(0, |orders| orders.iter().filter(|at| is_today(at)).count());
        if asked >= MOST_ASKED || (entry.is_order && today >= MOST_ORDERS) {
            return Ok(Arrival::TooMuch);
        }
        self.change(|kept| {
            if entry.is_order {
                let orders = kept.orders.entry(entry.server.clone()).or_default();
                orders.retain(is_today);
                orders.push(now);
            }
            kept.add(entry);
        })?;
        Ok(Arrival::New)
    }

    /// Where the work `id` stands; one that never came is refused from now on, as its message may still be on the way.
    /// None where `server` asked about too many of those within a [`DAY`].
    pub fn look(&mut self, server: &str, id: &str, now: u64) -> io::Result<Option<Standing>> {
        if let Some(known) = self.get(server, id) {
            return Ok(Some(known.standing()));
        }
        let is_missing = |entry: &Entry| entry.server == server && entry.stage == Stage::Missing;
        let is_full = self.kept.work.iter().filter(|entry| is_missing(entry)).count() >= MOST_MISSING;
        let is_due = |entry: &Entry| is_missing(entry) && entry.at.saturating_add(DAY) <= now;
        if is_full && !self.kept.work.iter().any(is_due) {
            return Ok(None);
        }
        let missing = Entry {
            server: server.to_owned(),
            id: id.to_owned(),
            at: now,
            project: String::new(),
            by: String::new(),
            is_order: false,
            stage: Stage::Missing,
            tab: None,
            order: None,
            errand: None,
        };
        let standing = missing.standing();
        self.change(|kept| {
            if is_full {
                kept.work.retain(|entry| !is_due(entry));
            }
            kept.work.push(missing);
        })?;
        Ok(Some(standing))
    }

    /// Changes the work `id`, unless it is over; whether it did.
    pub fn go_on(&mut self, (server, id): (&str, &str), change: impl FnOnce(&mut Entry)) -> io::Result<bool> {
        let open = |entry: &Entry| entry.server == server && entry.id == id && !entry.stage.is_over();
        if !self.kept.work.iter().any(open) {
            return Ok(false);
        }
        self.change(|kept| {
            if let Some(entry) = kept.work.iter_mut().find(|entry| open(entry)) {
                change(entry);
            }
        })?;
        Ok(true)
    }

    /// Ends all that `server` gave and that is not over: what waits for the user lapses, the rest is stopped. What was
    /// open is given as it was. It counts at once, and [`Taken::keep`] writes it down.
    pub fn part(&mut self, server: &str) -> Vec<Entry> {
        let mut open = Vec::new();
        for entry in &mut self.kept.work {
            if entry.server != server || entry.stage.is_over() {
                continue;
            }
            open.push(entry.clone());
            entry.stage = if entry.stage == Stage::Asked {
                Stage::Lapsed
            } else {
                Stage::Stopped
            };
        }
        self.kept.tidy();
        open
    }

    /// Writes down what counts already.
    pub fn keep(&self) -> io::Result<()> {
        atomic_write::write_json(&self.file, &self.kept)
    }

    /// Notes that what stands in `thread` goes back to `server`.
    pub fn note_thread(&mut self, thread: &str, server: &str) -> io::Result<()> {
        if self.kept.threads.get(thread).is_some_and(|known| known == server) {
            return Ok(());
        }
        self.change(|kept| drop(kept.threads.insert(thread.to_owned(), server.to_owned())))
    }

    /// The server whose work `thread` goes back to.
    pub fn origin(&self, thread: &str) -> Option<&str> {
        self.kept.threads.get(thread).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(id: &str, at: u64) -> Entry {
        let errand = Errand::Order {
            project: "p".into(),
            title: "t".into(),
            text: "x".into(),
        };
        Entry::new(("evo", id), at, "p", "Nightly", errand)
    }

    fn thread(id: &str) -> Entry {
        let errand = Errand::Start {
            project: "p".into(),
            agent: "claude".into(),
            text: "x".into(),
        };
        Entry::new(("evo", id), 1, "p", "Fix", errand)
    }

    fn opened() -> (ide_core::testing::Scratch, Taken) {
        let folder = ide_core::testing::scratch("taken");
        let taken = Taken::open(folder.path().join("taken.json")).unwrap();
        (folder, taken)
    }

    fn known(id: &str, stage: Stage) -> Arrival {
        Arrival::Known(Standing { id: id.into(), stage })
    }

    #[test]
    fn the_same_id_arrives_once_also_over_a_restart_and_another_server_has_ids_of_its_own() {
        let (folder, mut taken) = opened();
        assert_eq!(taken.arrive(thread("1")).unwrap(), Arrival::New);
        assert_eq!(taken.arrive(thread("1")).unwrap(), known("1", Stage::Asked));
        assert!(taken.go_on(("evo", "1"), |entry| entry.stage = Stage::Running).unwrap());
        let mut taken = Taken::open(folder.path().join("taken.json")).unwrap();
        assert_eq!(taken.arrive(thread("1")).unwrap(), known("1", Stage::Running));
        assert!(taken.get("evo", "1").unwrap().is_unbegun());
        let other = Entry {
            server: "nas".into(),
            ..thread("1")
        };
        assert_eq!(taken.arrive(other).unwrap(), Arrival::New);
    }

    #[test]
    fn an_id_that_was_looked_for_before_it_came_is_not_taken_any_more() {
        let (folder, mut taken) = opened();
        assert_eq!(taken.look("evo", "late", 1).unwrap().unwrap().stage, Stage::Missing);
        assert_eq!(taken.arrive(thread("late")).unwrap(), known("late", Stage::Missing));
        let mut taken = Taken::open(folder.path().join("taken.json")).unwrap();
        assert_eq!(taken.arrive(thread("late")).unwrap(), known("late", Stage::Missing));
    }

    #[test]
    fn a_question_does_not_outlive_the_server_and_what_is_over_stays_so() {
        let (folder, mut taken) = opened();
        taken.arrive(thread("1")).unwrap();
        let mut taken = Taken::open(folder.path().join("taken.json")).unwrap();
        assert_eq!(taken.look("evo", "1", 2).unwrap().unwrap().stage, Stage::Lapsed);
        assert!(!taken.go_on(("evo", "1"), |entry| entry.stage = Stage::Running).unwrap());
        assert_eq!(taken.look("evo", "1", 2).unwrap().unwrap().stage, Stage::Lapsed);
    }

    #[test]
    fn a_server_gives_five_orders_a_day_however_they_ended_and_has_five_questions_at_most() {
        let (_folder, mut taken) = opened();
        for place in 0..MOST_ORDERS {
            let id = format!("o{place}");
            assert_eq!(taken.arrive(order(&id, 100)).unwrap(), Arrival::New);
            taken.go_on(("evo", &id), |entry| entry.stage = Stage::Done).unwrap();
        }
        assert_eq!(
            taken.arrive(order("one more", 100 + DAY - 1)).unwrap(),
            Arrival::TooMuch
        );
        assert_eq!(taken.arrive(order("next day", 100 + DAY)).unwrap(), Arrival::New);
        for place in 1..MOST_ASKED {
            assert_eq!(taken.arrive(thread(&format!("t{place}"))).unwrap(), Arrival::New);
        }
        assert_eq!(taken.arrive(thread("one more")).unwrap(), Arrival::TooMuch);
    }

    #[test]
    fn nothing_counts_that_could_not_be_written_down() {
        let folder = ide_core::testing::scratch("taken-unwritable");
        let mut taken = Taken::open(folder.path().join("taken.json")).unwrap();
        std::fs::create_dir(folder.path().join("taken.json")).unwrap();
        assert!(taken.arrive(thread("1")).is_err());
        assert!(taken.get("evo", "1").is_none());
    }

    #[test]
    fn what_is_to_be_done_is_kept_until_it_began() {
        let (folder, mut taken) = opened();
        taken.arrive(thread("1")).unwrap();
        taken.go_on(("evo", "1"), |entry| entry.stage = Stage::Running).unwrap();
        let mut taken = Taken::open(folder.path().join("taken.json")).unwrap();
        assert!(taken.get("evo", "1").unwrap().errand.is_some());
        taken.go_on(("evo", "1"), |entry| entry.tab = Some("t".into())).unwrap();
        let mut taken = Taken::open(folder.path().join("taken.json")).unwrap();
        assert!(
            taken.get("evo", "1").unwrap().is_unbegun(),
            "a tab alone has no text yet"
        );
        taken.go_on(("evo", "1"), |entry| entry.errand = None).unwrap();
        assert!(!taken.get("evo", "1").unwrap().is_unbegun());
    }

    #[test]
    fn questions_about_unknown_ids_displace_neither_the_count_of_a_day_nor_what_came_before() {
        let (folder, mut taken) = opened();
        let nas = Entry {
            server: "nas".into(),
            ..thread("theirs")
        };
        taken.arrive(nas).unwrap();
        taken.look("nas", "never", 100).unwrap();
        for place in 0..MOST_ORDERS {
            let id = format!("o{place}");
            taken.arrive(order(&id, 100)).unwrap();
            taken.go_on(("evo", &id), |entry| entry.stage = Stage::Done).unwrap();
        }
        let missing = |place| Entry {
            at: 100,
            stage: Stage::Missing,
            ..thread(&format!("m{place}"))
        };
        taken.kept.work.extend((1..MOST_MISSING).map(missing));
        assert!(taken.look("evo", "m0", 100).unwrap().is_some());
        assert_eq!(taken.look("evo", "one more", 100).unwrap(), None);
        assert!(taken.look("nas", "another", 100).unwrap().is_some(), "each has its own");
        let mut taken = Taken::open(folder.path().join("taken.json")).unwrap();
        assert_eq!(taken.arrive(order("sixth", 101)).unwrap(), Arrival::TooMuch);
        assert_eq!(taken.arrive(order("o0", 101)).unwrap(), known("o0", Stage::Done));
        assert_eq!(taken.arrive(thread("m0")).unwrap(), known("m0", Stage::Missing));
        assert_eq!(taken.look("nas", "never", 101).unwrap().unwrap().stage, Stage::Missing);
        assert!(taken.get("nas", "never").is_some() && taken.get("nas", "theirs").is_some());
        assert!(taken.look("evo", "one more", 100 + DAY).unwrap().is_some());
    }

    #[test]
    fn the_orders_of_a_day_count_although_their_entries_left_and_one_server_displaces_only_its_own() {
        let (folder, mut taken) = opened();
        let nas = Entry {
            server: "nas".into(),
            stage: Stage::Done,
            ..thread("theirs")
        };
        taken.arrive(nas).unwrap();
        for place in 0..MOST_ORDERS {
            let done = Entry {
                stage: Stage::Done,
                ..order(&format!("o{place}"), 100)
            };
            taken.arrive(done).unwrap();
        }
        let done = |place| Entry {
            stage: Stage::Done,
            ..thread(&format!("t{place}"))
        };
        taken.kept.work.extend((0..MOST).map(done));
        taken.arrive(thread("last")).unwrap();
        assert!(taken.get("evo", "o0").is_none(), "its entry left");
        assert!(taken.get("nas", "theirs").is_some());
        let mut taken = Taken::open(folder.path().join("taken.json")).unwrap();
        assert_eq!(taken.arrive(order("sixth", 101)).unwrap(), Arrival::TooMuch);
    }

    #[test]
    fn a_server_that_is_disconnected_leaves_nothing_open_and_another_ones_work_alone() {
        let (folder, mut taken) = opened();
        let other = Entry {
            server: "nas".into(),
            ..thread("3")
        };
        for entry in [thread("1"), thread("2"), other] {
            taken.arrive(entry).unwrap();
        }
        taken.go_on(("evo", "2"), |entry| entry.stage = Stage::Running).unwrap();
        std::fs::remove_file(folder.path().join("taken.json")).unwrap();
        std::fs::create_dir(folder.path().join("taken.json")).unwrap();
        let open: Vec<Stage> = (taken.part("evo").iter()).map(|entry| entry.stage).collect();
        assert!(taken.keep().is_err(), "it could not be written down");
        assert_eq!(open, [Stage::Asked, Stage::Running]);
        let stage = |server, id| taken.get(server, id).unwrap().stage;
        assert_eq!(stage("evo", "1"), Stage::Lapsed);
        assert_eq!(stage("evo", "2"), Stage::Stopped);
        assert_eq!(stage("nas", "3"), Stage::Asked);
    }

    #[test]
    fn a_thread_keeps_the_server_it_goes_back_to() {
        let (folder, mut taken) = opened();
        taken.note_thread("t1", "evo").unwrap();
        let taken = Taken::open(folder.path().join("taken.json")).unwrap();
        assert_eq!((taken.origin("t1"), taken.origin("t2")), (Some("evo"), None));
    }
}
