//! What the central workspace does by itself (docs/phase-43.md, E631): its reminders and reports lie in a book of the
//! automations of their own, sealed like the conversation, so neither a list of the projects' automations nor another
//! server shows them.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::Arc;

use ide_automations::{Automation, Book, Brief, Moment, Schedule, Shelf, Weekday, Work, templates};

use serde_json::Value;

use crate::seal::Vault;

pub(crate) const FILE: &str = "plans";
pub(crate) const SEEN: &str = "plans-seen";

/// The most reminders and reports, and the most of them the agent proposes at once.
pub const MOST: usize = 150;
pub const PROPOSED: usize = 10;

struct Sealed(Arc<Vault>);

impl Shelf for Sealed {
    fn read(&self) -> io::Result<Option<Vec<u8>>> {
        self.0.read_bytes(FILE)
    }

    fn write(&self, content: &[u8]) -> io::Result<()> {
        self.0.write_bytes(FILE, content.to_vec())
    }
}

/// What `content` keeps of the reminders and reports, as it goes to another server.
pub(crate) fn carried(content: &[u8]) -> serde_json::Result<Vec<u8>> {
    let mut book = serde_json::from_slice(content)?;
    plain(&mut book);
    serde_json::to_vec(&book)
}

/// Drops from the reminders and reports in `book` what no central workspace has, and what the user agreed to elsewhere.
fn plain(book: &mut Value) {
    let Some(kept) = book.get_mut("automations").and_then(Value::as_array_mut) else {
        return;
    };
    kept.retain(|kept| {
        let kind = kept.pointer("/automation/work/kind").and_then(Value::as_str);
        matches!(kind, Some("reminder" | "brief"))
    });
    for kept in kept.iter_mut().filter_map(Value::as_object_mut) {
        kept.remove("agreed");
    }
}

pub(crate) fn carried_seen(content: &[u8]) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec(&serde_json::from_slice::<BTreeMap<String, BTreeSet<String>>>(content)?)
}

pub struct Plans {
    vault: Arc<Vault>,
    pub book: Book,
    /// The marks of what the last run of each report had before it.
    seen: BTreeMap<String, BTreeSet<String>>,
}

impl Plans {
    /// What `vault` keeps at `now`; `stopped` hears of a report that failed too often.
    pub fn open(vault: Arc<Vault>, now: u64, stopped: impl FnMut(&str, &str)) -> io::Result<Plans> {
        let book = Book::on_shelf(Box::new(Sealed(Arc::clone(&vault))), now, stopped)?;
        let seen = vault.read(SEEN)?.unwrap_or_default();
        Ok(Plans { vault, book, seen })
    }

    /// Whether one of `entries`, marks of what the report `id` is about now, was not there at its last run.
    pub fn has_news(&self, id: &str, entries: &BTreeSet<String>) -> bool {
        let seen = self.seen.get(id);
        entries
            .iter()
            .any(|entry| seen.is_none_or(|seen| !seen.contains(entry)))
    }

    /// Keeps what the report `id` had before it.
    pub fn saw(&mut self, id: &str, entries: BTreeSet<String>) -> io::Result<()> {
        self.seen.insert(id.to_owned(), entries);
        self.vault.write(SEEN, &self.seen)
    }

    pub fn remove(&mut self, id: &str) -> io::Result<()> {
        self.book.remove(id);
        if self.seen.remove(id).is_some() {
            self.vault.write(SEEN, &self.seen)?;
        }
        Ok(())
    }
}

/// The reports a user can set up for the central workspace `central`, with the words of the templates of the same
/// name; each has an id of its own, so there is one of it at most.
pub fn offered(central: &str) -> Vec<(&'static templates::Template, Automation)> {
    let workdays = || Weekday::ALL.into_iter().take(5).collect::<Vec<_>>();
    let times = [
        ("morning", Moment::of(8, 0), workdays()),
        ("evening", Moment::of(17, 30), workdays()),
    ];
    let found = times.into_iter().filter_map(|(id, at, days)| {
        let template = templates::Template::find(id)?;
        let automation = Automation {
            id: id.to_owned(),
            name: template.name().to_owned(),
            workspace: central.to_owned(),
            work: Work::Brief(Brief {
                text: template.text.to_owned(),
                projects: true,
                ..Brief::default()
            }),
            schedule: Schedule::Day { at, days },
            on: false,
            most_minutes: None,
        };
        Some((template, automation))
    });
    found.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seal::new_key;

    #[test]
    fn plans_are_sealed_and_a_report_knows_what_it_had() {
        let folder = ide_core::testing::scratch("central-plans");
        let key = new_key().unwrap();
        let open = || {
            let vault = Vault::open(folder.path().to_path_buf(), &key).unwrap();
            Plans::open(Arc::new(vault), 1000, |_, _| {}).unwrap()
        };
        let mut plans = open();
        let (_, morning) = offered("c").remove(0);
        assert!(morning.work.is_valid() && !morning.on);
        plans.book.set(morning, 1000).unwrap();
        let marks = |names: &[&str]| -> BTreeSet<String> { names.iter().map(|name| (*name).to_owned()).collect() };
        assert!(plans.has_news("morning", &marks(&["a"])) && !plans.has_news("morning", &marks(&[])));
        plans.saw("morning", marks(&["a", "b"])).unwrap();

        let mut plans = open();
        assert!(plans.book.get("morning").is_some());
        assert!(!plans.has_news("morning", &marks(&["a"])), "less is no news");
        assert!(plans.has_news("morning", &marks(&["a", "c"])));
        for file in std::fs::read_dir(folder.path()).unwrap() {
            let bytes = std::fs::read(file.unwrap().path()).unwrap();
            assert!(!String::from_utf8_lossy(&bytes).contains("morning"));
        }
        plans.remove("morning").unwrap();
        assert!(plans.has_news("morning", &marks(&["a"])));
    }
}
