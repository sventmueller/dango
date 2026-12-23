//! Searching a session's screen and history (F104) in steps that each hold the screen briefly: the caller waits for a
//! short history, a thread goes on through a long one.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use ide_core::explain::Explained;
use ide_vt::search::Options;

use super::{Session, Shared};
use crate::screen::search::{Asked, Search, Step};

/// How long the caller of `Session::find` goes through the rows itself, a few thousand of them, before a thread
/// takes over.
const WAIT: Duration = Duration::from_millis(4);

/// What a search found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Found {
    /// How many matches there are, at most 10 000.
    pub count: usize,
    /// Which one shows, from 0.
    pub current: Option<usize>,
}

impl Session {
    /// Searches the screen and history for `pattern` and shows the newest match in view or above, or, for the pattern
    /// searched last, the next match or the previous one (F104); an error for an invalid expression.
    ///
    /// `None` while a long history is searched on another thread: `found` then hears there once the match shows, unless
    /// another call or `end_find` came first. A call for the same pattern meanwhile steps on from the match it will show.
    pub fn find(
        &self,
        pattern: &str,
        options: Options,
        forward: bool,
        found: impl FnOnce(Found) + Send + 'static,
    ) -> Result<Option<Found>, Explained> {
        let asked = {
            let mut own = self.shared.own.lock();
            let asked = own.find(pattern, options, forward)?;
            if matches!(asked, Asked::Joined) {
                // The search runs, as `own` just said under the same lock.
                let _ = own.find.tell(Box::new(found));
                return Ok(None);
            }
            asked
        };
        let mut search = match asked {
            Asked::Shown(shown) => return Ok(Some(shown)),
            Asked::Begun(search) => search,
            Asked::Joined => return Ok(None),
        };
        let start = Instant::now();
        while start.elapsed() < WAIT {
            match self.shared.step(&mut search) {
                Step::More => {}
                Step::Done(shown, _) => return Ok(Some(shown)),
                Step::Stale => return Ok(None),
            }
        }
        if self.shared.own.lock().find.tell(Box::new(found)).is_ok() {
            let shared = Arc::clone(&self.shared);
            ide_core::thread::detach_or_run("terminal-search", move || shared.search_on(search));
        }
        Ok(None)
    }

    /// Ends the search and its highlight, also of a search that still runs, whose caller then hears nothing.
    pub fn end_find(&self) {
        self.shared.own.lock().end_find();
    }
}

impl Shared {
    /// Takes `search` a step on, holding the screen only while it reads rows.
    fn step(&self, search: &mut Search) -> Step {
        let step = search.read(&mut self.own.lock());
        if let Step::More = step {
            search.search();
        }
        step
    }

    /// Takes `search` to its end, or until it is stale or the session closed.
    fn search_on(&self, mut search: Search) {
        while !self.closed.load(Ordering::Acquire) {
            match self.step(&mut search) {
                Step::More => {}
                Step::Done(found, hears) => {
                    if let Some(hears) = hears {
                        hears(found);
                    }
                    return;
                }
                Step::Stale => return,
            }
        }
    }
}
