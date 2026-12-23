//! The agents found for each base path. Looking for them reads the login shell's PATH and the folders there, which
//! would hold up a menu that asks as it validates, so a search runs on a thread of its own. What is found before the
//! login shell's environment is known stands in until a search that waited for it replaces it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use dispatch2::MainThreadBound;
use ide_ui_common::util::main_soon;
use objc2::MainThreadMarker;

use crate::Agent;

/// How long a search waits for the login shell's environment, which names the PATH it looks along.
const ENVIRONMENT: Duration = Duration::from_secs(15);

struct Found {
    agents: Vec<Agent>,
    /// Found before the login shell's environment was known.
    provisional: bool,
}

/// The agents found for each base path, and the searches that run.
#[derive(Default)]
pub(crate) struct Offered {
    found: RefCell<HashMap<PathBuf, Found>>,
    /// The base paths a search runs for, with the generation it started in.
    searching: RefCell<HashMap<PathBuf, u64>>,
    /// Counts the changes of the agents; what a search of an earlier one found is out of date.
    generation: Cell<u64>,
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
        self.generation.set(self.generation.get() + 1);
    }

    fn is_searching(&self, base: &Path) -> bool {
        self.searching.borrow().get(base) == Some(&self.generation.get())
    }

    /// Notes a search for `base` that starts; the generation it belongs to.
    fn begin(&self, base: &Path) -> u64 {
        let generation = self.generation.get();
        self.searching.borrow_mut().insert(base.to_path_buf(), generation);
        generation
    }

    /// Takes in what the search of `generation` for `base` found, or nothing where it did not run.
    fn end(&self, base: &Path, generation: u64, found: Option<(Vec<Agent>, bool)>) {
        let mut searching = self.searching.borrow_mut();
        if searching.get(base) == Some(&generation) {
            searching.remove(base);
        }
        drop(searching);
        if let Some((agents, known)) = found
            && generation == self.generation.get()
        {
            self.keep(base, agents, known);
        }
    }
}

/// Looks for the agents of `base` on a thread of its own, once the login shell's environment is known or the wait for
/// it ended, unless a search for it runs already; what it finds goes to the `offered` agents of `state`.
pub(crate) fn search(state: &Rc<crate::State>, base: &Path) {
    let offered = &state.offered;
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    if offered.is_searching(base) {
        return;
    }
    let generation = offered.begin(base);
    let at = base.to_path_buf();
    let back = MainThreadBound::new(state.clone(), mtm);
    let started = ide_ui_common::util::spawn_with("agent-search", back, move |back| {
        let known = ide_ui_common::workspace_host::try_environment(ENVIRONMENT).is_some();
        let agents = crate::find_agents(&at);
        main_soon(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                let found = Some((agents, known));
                back.into_inner(mtm).offered.end(&at, generation, found);
            }
        });
    });
    if let Err((_, why)) = started {
        offered.end(base, generation, None);
        ide_core::diag::report("looking for the agents", &why);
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
        let generation = offered.begin(base);
        assert_eq!(
            offered.lookup(base),
            (Some(vec![Agent::Codex]), false),
            "one search at a time"
        );
        offered.end(base, generation, Some((vec![Agent::Claude, Agent::Codex], true)));
        assert_eq!(offered.lookup(base), (Some(vec![Agent::Claude, Agent::Codex]), false));
    }

    #[test]
    fn a_search_from_before_a_change_brings_nothing_and_does_not_hold_up_the_next() {
        let offered = Offered::default();
        let base = Path::new("/w");
        let stale = offered.begin(base);
        offered.clear();
        assert_eq!(offered.lookup(base), (None, true), "a new search may start at once");
        let fresh = offered.begin(base);
        offered.end(base, stale, Some((vec![Agent::Codex], true)));
        assert_eq!(
            offered.lookup(base),
            (None, false),
            "the stale search ended, the fresh one runs"
        );
        offered.end(base, fresh, Some((vec![Agent::Claude], true)));
        assert_eq!(offered.lookup(base), (Some(vec![Agent::Claude]), false));
    }

    #[test]
    fn a_search_that_found_nothing_lets_the_next_start() {
        let offered = Offered::default();
        let base = Path::new("/w");
        let generation = offered.begin(base);
        offered.end(base, generation, None);
        assert_eq!(offered.lookup(base), (None, true));
    }
}
