//! The automations a server keeps (E592), what of them runs now, and the sleep of the thread that starts
//! them.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use ide_automations::{Book, Ending, Inbox, Marks};
use ide_connectors::rights::Marks as Whose;
use ide_core::{IgnoringPoison, LockRepairing};

use crate::automation_rights::Own;

/// How long the thread sleeps at most, so it notices a clock that was set and a machine that slept.
const NAP: Duration = Duration::from_secs(20);

/// How often it looks after the agents that work.
const LOOK: Duration = Duration::from_secs(2);

/// The entries of one automation, which its looks and its runs share.
pub(crate) type Shared = Arc<Mutex<Inbox>>;

/// The automations this server keeps; none until it reads them.
#[derive(Default)]
pub(crate) struct Automations {
    /// The folder of the scripts as they run and what they print.
    pub(crate) runs: OnceLock<PathBuf>,
    pub(crate) state: Mutex<State>,
    pub(crate) changed: Condvar,
    /// The entries of those that wait for something new, by automation.
    inboxes: Mutex<HashMap<String, Shared>>,
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) book: Book,
    pub(crate) working: Vec<Working>,
    /// The names of the scripts that run.
    pub(crate) scripts: Vec<String>,
    /// When the orders of the runs are looked at again.
    pub(crate) orders_due: Option<std::time::Instant>,
    /// The automations that look for something new right now.
    pub(crate) looking: HashSet<String>,
    /// Since when the source of an automation is not reached, in seconds since 1970.
    pub(crate) unreached: HashMap<String, u64>,
    pub(crate) agreements: Agreements,
}

/// What the user agreed to as it stands among the server's secrets.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) enum Agreements {
    #[default]
    Unread,
    /// They could not be read, which was told; every automation waits for the user.
    Unreadable,
    Kept(Marks),
}

/// An agent that works on a prompt.
#[derive(Clone)]
pub(crate) struct Working {
    pub(crate) run: RunId,
    pub(crate) tab: String,
    pub(crate) session: u64,
    /// When the run has taken as long as it may, in seconds since 1970.
    pub(crate) until: u64,
    /// Since when its agent waits for the user, which does not count.
    pub(crate) asks_since: Option<u64>,
    pub(crate) own: Arc<Own>,
    pub(crate) after: Option<Arc<After>>,
}

/// What the server does once an agent ended with its last words and content of whose in its context; how the run ended.
pub(crate) type After = dyn Fn(&str, Whose) -> Ending + Send + Sync;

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

    /// The entries that wait for a run of the automation `id`.
    pub(crate) fn inbox(&self, id: &str) -> std::io::Result<Shared> {
        let runs = (self.runs.get()).ok_or_else(|| std::io::Error::other("this server keeps no automations"))?;
        let mut inboxes = self
            .inboxes
            .lock_repairing("the entries of automations", HashMap::clear);
        if let Some(inbox) = inboxes.get(id) {
            return Ok(Arc::clone(inbox));
        }
        let inbox = Arc::new(Mutex::new(Inbox::open(runs.join(id).join("inbox.json"))?));
        inboxes.insert(id.to_owned(), Arc::clone(&inbox));
        Ok(inbox)
    }

    /// Forgets the entries of the automation `id`, which is gone.
    pub(crate) fn forget_inbox(&self, id: &str) {
        let mut inboxes = self
            .inboxes
            .lock_repairing("the entries of automations", HashMap::clear);
        inboxes.remove(id);
        // Only a kept one names a folder of its own.
        let is_kept = self.state().book.get(id).is_some();
        if let Some(runs) = self.runs.get().filter(|_| is_kept)
            && let Err(error) = ide_core::atomic_write::remove(&runs.join(id).join("inbox.json"))
        {
            ide_core::diag::report("forgetting the entries of an automation", error);
        }
    }

    /// Keeps how `run` ended; the automation's name where that was one failure too many, which switched it off.
    pub(crate) fn end(&self, run: &RunId, ending: Ending) -> Option<String> {
        let times = (run.started, now());
        let mut state = self.state();
        let gave_up = state.book.end(&run.automation, times, ending);
        gave_up.then(|| state.book.name(&run.automation)).flatten()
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
