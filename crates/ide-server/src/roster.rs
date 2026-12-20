//! A list clients read with a revision that rises with every change of what it shows, and whose news they hear once
//! until one of them asks for the list again, so a list that changes on and on floods no one.

use std::sync::{Mutex, MutexGuard};

use ide_core::LockRepairing;

struct Shown<T> {
    revision: u64,
    entries: Vec<T>,
    /// Whether the clients heard of a change nobody asked for since.
    told: bool,
}

impl<T: PartialEq> Shown<T> {
    /// Takes in what the list shows now; the revision to tell the clients, if they have to hear one.
    fn take(&mut self, entries: Vec<T>) -> Option<u64> {
        if entries == self.entries {
            return None;
        }
        self.entries = entries;
        self.revision += 1;
        (!std::mem::replace(&mut self.told, true)).then_some(self.revision)
    }
}

pub(crate) struct Roster<T>(Mutex<Shown<T>>);

impl<T> Default for Roster<T> {
    fn default() -> Roster<T> {
        Roster(Mutex::new(Shown {
            revision: 0,
            entries: Vec::new(),
            told: false,
        }))
    }
}

impl<T: PartialEq + Clone> Roster<T> {
    /// The list, told anew where a look at it broke off.
    fn lock(&self) -> MutexGuard<'_, Shown<T>> {
        self.0
            .lock_repairing("a list the clients read", |shown| shown.told = false)
    }

    /// The list's revision as it was last looked at.
    pub(crate) fn revision(&self) -> u64 {
        self.lock().revision
    }

    /// Looks whether the list changed; the revision to tell the clients, once the caller holds no lock. `read` runs
    /// under the list's lock, so two looks at once take in what they read in its order.
    pub(crate) fn look(&self, read: impl FnOnce() -> Vec<T>) -> Option<u64> {
        let mut shown = self.lock();
        let entries = read();
        shown.take(entries)
    }

    /// The list for a client that asks, with its revision, and a revision the others have to hear.
    pub(crate) fn ask(&self, read: impl FnOnce() -> Vec<T>) -> (u64, Vec<T>, Option<u64>) {
        let mut shown = self.lock();
        let entries = read();
        let news = shown.take(entries);
        shown.told = false;
        (shown.revision, shown.entries.clone(), news)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_that_changes_on_and_on_is_told_once_until_a_client_asks_for_it() {
        let roster = Roster::default();
        assert_eq!(roster.look(Vec::new), None, "nothing is there and nothing changed");
        let news = |from: u32| {
            (from..from + 1000)
                .filter_map(|n| roster.look(|| vec![n]))
                .collect::<Vec<u64>>()
        };
        assert_eq!(news(0), [1]);
        assert_eq!(roster.ask(|| vec![999]), (1000, vec![999], None));
        assert_eq!(roster.look(|| vec![999]), None);
        assert_eq!(news(1000), [1001], "the next change after a client asked is told");
    }

    #[test]
    fn a_change_a_client_finds_by_asking_is_told_to_the_others() {
        let roster = Roster::default();
        assert_eq!(roster.ask(|| vec!['a']), (1, vec!['a'], Some(1)));
        assert_eq!(roster.ask(|| vec!['a']), (1, vec!['a'], None));
        assert_eq!(roster.look(|| vec!['b']), Some(2), "and the next one too");
        assert_eq!(roster.ask(|| vec!['c']), (3, vec!['c'], None), "they ask for it anyway");
    }
}
