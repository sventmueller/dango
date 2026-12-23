//! The agents found for each base path and the searches for them that run. What is found before the login shell's
//! environment is known stands in until a search that waited for it replaces it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ide_ui_common::reading::{Ended, Reading, Ticket};

use crate::Agent;

struct Found {
    agents: Vec<Agent>,
    /// Found before the login shell's environment was known.
    provisional: bool,
}

/// The agents found for each base path, and the searches that run.
#[derive(Default)]
pub(crate) struct Offered {
    found: RefCell<HashMap<PathBuf, Found>>,
    /// The searches for each base path. An entry stays, as a search given up would pass for the first one of a new entry.
    searches: RefCell<HashMap<PathBuf, Reading<()>>>,
}

impl Offered {
    /// What was found for `base`, and whether a search for it is to start: none ran yet, or what was found stands in.
    pub(crate) fn lookup(&self, base: &Path) -> (Option<Vec<Agent>>, bool) {
        let found = self.found.borrow();
        match found.get(base) {
            Some(found) => (
                Some(found.agents.clone()),
                found.provisional && !self.is_searching(base),
            ),
            None => (None, !self.is_searching(base)),
        }
    }

    /// Keeps `agents`, found for `base`; `known` tells whether the login shell's environment was known then.
    pub(crate) fn keep(&self, base: &Path, agents: Vec<Agent>, known: bool) {
        self.found.borrow_mut().insert(
            base.to_path_buf(),
            Found {
                agents,
                provisional: !known,
            },
        );
    }

    /// Forgets what was found; a search that runs brings nothing.
    pub(crate) fn clear(&self) {
        self.found.borrow_mut().clear();
        self.searches.borrow_mut().values_mut().for_each(Reading::abandon);
    }

    fn is_searching(&self, base: &Path) -> bool {
        self.searches.borrow().get(base).is_some_and(Reading::is_running)
    }

    /// Notes a search for `base` that starts now; none where one runs.
    pub(crate) fn begin(&self, base: &Path) -> Option<Ticket<()>> {
        if self.is_searching(base) {
            return None;
        }
        self.searches
            .borrow_mut()
            .entry(base.to_path_buf())
            .or_default()
            .begin()
    }

    /// Takes in what the search `ticket` for `base` found, or nothing where it did not run.
    pub(crate) fn end(&self, base: &Path, ticket: &Ticket<()>, found: Option<(Vec<Agent>, bool)>) {
        let mut searches = self.searches.borrow_mut();
        let ended = searches.get_mut(base).map_or(Ended::Stale, |search| search.end(ticket));
        drop(searches);
        if let (Ended::Current { .. }, Some((agents, known))) = (ended, found) {
            self.keep(base, agents, known);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_found_before_the_environment_stands_in_until_a_search_replaces_it() {
        let offered = Offered::default();
        let base = Path::new("/w");
        assert_eq!(offered.lookup(base), (None, true), "nothing found, so a search starts");
        offered.keep(base, vec![Agent::Codex], false);
        assert_eq!(offered.lookup(base), (Some(vec![Agent::Codex]), true));
        let search = offered.begin(base).expect("no search runs");
        assert_eq!(
            offered.lookup(base),
            (Some(vec![Agent::Codex]), false),
            "one search at a time"
        );
        offered.end(base, &search, Some((vec![Agent::Claude, Agent::Codex], true)));
        assert_eq!(offered.lookup(base), (Some(vec![Agent::Claude, Agent::Codex]), false));
    }

    #[test]
    fn a_search_from_before_a_change_brings_nothing_and_does_not_hold_up_the_next() {
        let offered = Offered::default();
        let base = Path::new("/w");
        let stale = offered.begin(base).expect("no search runs");
        offered.clear();
        assert_eq!(offered.lookup(base), (None, true), "a new search may start at once");
        let fresh = offered.begin(base).expect("the search given up is no hindrance");
        offered.end(base, &stale, Some((vec![Agent::Codex], true)));
        assert_eq!(
            offered.lookup(base),
            (None, false),
            "the stale search ended, the fresh one runs"
        );
        offered.end(base, &fresh, Some((vec![Agent::Claude], true)));
        assert_eq!(offered.lookup(base), (Some(vec![Agent::Claude]), false));
    }

    #[test]
    fn a_search_that_found_nothing_lets_the_next_start() {
        let offered = Offered::default();
        let base = Path::new("/w");
        let search = offered.begin(base).expect("no search runs");
        offered.end(base, &search, None);
        assert_eq!(offered.lookup(base), (None, true));
    }
}
