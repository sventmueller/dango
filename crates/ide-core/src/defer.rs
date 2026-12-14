//! Updates that may wait while the user gives input (E331): an agent's stream, a terminal's output out of focus, a
//! language server's diagnostics. Each waits under a key; a later update of the same key replaces the one still
//! waiting and keeps its place, as only the newest state of what it shows matters. A turn yields to input that came
//! within the last frame, so that input and its frame go first, but never more than `YIELDS` turns in a row, so the
//! updates keep moving under steady typing.

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How many turns in a row may yield to input before the updates run anyway.
pub const YIELDS: u32 = 2;
/// How long one turn runs updates before it leaves the rest to the next.
pub const BUDGET: Duration = Duration::from_millis(4);

/// What an update shows the newest state of.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    /// What an agent session reported, by the session's id.
    Session(u64),
    /// A terminal's screen, by the view's id.
    Terminal(u64),
    /// The diagnostics a language server published for a document.
    Diagnostics {
        /// The folder the server works in.
        folder: PathBuf,
        /// The server's slot in that folder.
        slot: u64,
        /// The document.
        uri: String,
    },
}

/// What a turn does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    /// Runs the updates, oldest first, through `Queue::pop`.
    Run,
    /// Yields to input: another turn has to come after the next frame.
    Wait,
}

/// What the queue went through, for the measurements.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    /// Updates run.
    pub run: u64,
    /// Updates a later one of the same key replaced before they ran.
    pub replaced: u64,
    /// Turns that yielded to input.
    pub yielded: u64,
    /// The longest an update waited from its key's first put until it ran.
    pub longest: Duration,
}

/// The updates waiting, by key, each with its place in line and when its key began to wait.
pub struct Queue<K, J> {
    waiting: HashMap<K, (u64, Instant, J)>,
    line: BTreeMap<u64, K>,
    next: u64,
    /// Turns yielded in a row.
    yields: u32,
    /// A turn is asked for and has not begun.
    asked: bool,
    stats: Stats,
}

impl<K, J> Default for Queue<K, J> {
    fn default() -> Self {
        Queue {
            waiting: HashMap::new(),
            line: BTreeMap::new(),
            next: 0,
            yields: 0,
            asked: false,
            stats: Stats::default(),
        }
    }
}

impl<K: Clone + Eq + Hash, J> Queue<K, J> {
    /// Puts `job` under `key` at `now`, replacing the one waiting there in its place; whether a turn has to be asked
    /// for, as none is.
    pub fn put(&mut self, key: K, job: J, now: Instant) -> bool {
        if let Some(waiting) = self.waiting.get_mut(&key) {
            waiting.2 = job;
            self.stats.replaced += 1;
        } else {
            let place = self.next;
            self.next += 1;
            self.line.insert(place, key.clone());
            self.waiting.insert(key, (place, now, job));
        }
        !std::mem::replace(&mut self.asked, true)
    }

    /// Begins a turn: yields while `input` came within the last frame, unless it yielded `YIELDS` turns in a row.
    pub fn turn(&mut self, input: bool) -> Turn {
        self.asked = false;
        if self.waiting.is_empty() {
            self.yields = 0;
            return Turn::Run;
        }
        if input && self.yields < YIELDS {
            self.yields += 1;
            self.stats.yielded += 1;
            self.asked = true;
            return Turn::Wait;
        }
        self.yields = 0;
        Turn::Run
    }

    /// The update waiting longest, run at `now`.
    pub fn pop(&mut self, now: Instant) -> Option<J> {
        let (_, key) = self.line.pop_first()?;
        let (_, since, job) = self.waiting.remove(&key)?;
        self.stats.run += 1;
        self.stats.longest = self.stats.longest.max(now.saturating_duration_since(since));
        Some(job)
    }

    /// Ends a turn; whether updates are left, for which a turn has to be asked for, as none is.
    pub fn end(&mut self) -> bool {
        !self.waiting.is_empty() && !std::mem::replace(&mut self.asked, true)
    }

    /// How many updates wait.
    pub fn len(&self) -> usize {
        self.waiting.len()
    }

    /// Whether none waits.
    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// What the queue went through so far.
    pub fn stats(&self) -> Stats {
        self.stats
    }
}

#[cfg(test)]
#[path = "defer_tests.rs"]
mod tests;
