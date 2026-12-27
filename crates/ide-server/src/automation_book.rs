//! The automations a server without a Mac keeps (E574), what of them runs now, and the sleep of the thread that starts
//! them.

use std::path::PathBuf;
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use ide_automations::{Book, Outcome};
use ide_core::{IgnoringPoison, LockRepairing};

/// How long the thread sleeps at most, so it notices a clock that was set and a machine that slept.
const NAP: Duration = Duration::from_secs(20);

/// How often it looks after the agents that work.
const LOOK: Duration = Duration::from_secs(2);

/// The automations this server keeps; none on a Mac.
#[derive(Default)]
pub(crate) struct Automations {
    /// The folder of the scripts as they run and what they print.
    pub(crate) runs: OnceLock<PathBuf>,
    pub(crate) state: Mutex<State>,
    pub(crate) changed: Condvar,
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) book: Book,
    pub(crate) working: Vec<Working>,
    /// The names of the scripts that run.
    pub(crate) scripts: Vec<String>,
}

/// An agent that works on a prompt.
pub(crate) struct Working {
    pub(crate) run: RunId,
    pub(crate) tab: String,
    pub(crate) session: u64,
}

/// One run of an automation: its id and when it began.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RunId {
    pub(crate) automation: String,
    pub(crate) started: u64,
}

pub(crate) fn now() -> u64 {
    ide_core::clock::now_ms() / 1000
}

impl Automations {
    pub(crate) fn are_kept(&self) -> bool {
        self.runs.get().is_some()
    }

    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock_repairing("the automations", |_| {})
    }

    /// The names of the scripts that run, which the server's end would stop.
    pub(crate) fn scripts(&self) -> Vec<String> {
        self.state().scripts.clone()
    }

    pub(crate) fn end(&self, run: &RunId, outcome: Outcome, output: &str) {
        let times = (run.started, now());
        self.state().book.end(&run.automation, times, outcome, output);
    }

    /// Sleeps until something may be due.
    pub(crate) fn sleep(&self) {
        let state = self.state();
        let due = (state.book.next()).map_or(NAP, |due| Duration::from_secs(due.saturating_sub(now())));
        let most = if state.working.is_empty() { NAP } else { LOOK };
        // At least a moment, as one that is due but could not begin would keep the thread busy.
        let nap = due.clamp(Duration::from_millis(200), most);
        drop(self.changed.wait_timeout(state, nap).ignoring_poison());
    }
}
