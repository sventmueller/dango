//! What a builder session's desk shares between the main thread and the one that runs its checks (E493).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use ide_core::{Cancel, LockRepairing};
use ide_factory::effect::SandboxRun;

/// How long the work after a turn waits for a stopped check, longer than the supervisor takes to confirm an end.
const QUIET: Duration = Duration::from_secs(15);

pub(super) const PENDING: &str = "pending";

/// The folder below `desk` where the builder asks, the one it may write to.
pub(super) fn asks(desk: &Path) -> PathBuf {
    desk.join("ask")
}

/// The check commands a builder may ask for, by name.
pub(super) type Checks = Vec<(String, SandboxRun)>;

#[derive(Default)]
pub(super) struct State {
    /// The checks of the running turn; none between turns.
    pub(super) checks: Option<Checks>,
    /// What stops the running check.
    pub(super) running: Option<Cancel>,
    pub(super) ended: bool,
}

#[derive(Default)]
pub(super) struct Shared {
    pub(super) state: Mutex<State>,
    pub(super) changed: Condvar,
}

/// Where one builder session asks for checks.
#[derive(Clone)]
pub(super) struct Desk {
    pub(super) shared: Arc<Shared>,
    pub(super) folder: PathBuf,
}

impl Desk {
    /// The desk in `folder`, where nobody takes requests yet.
    pub(super) fn at(folder: PathBuf) -> Desk {
        Desk {
            shared: Arc::default(),
            folder,
        }
    }

    pub(super) fn state(&self) -> MutexGuard<'_, State> {
        self.shared.state.lock_repairing("a builder's checks", |state| {
            state.checks = None;
            state.running = None;
        })
    }

    /// A turn begins, whose requests are for `checks`.
    pub(super) fn open(&self, checks: Checks) {
        let (pending, lock) = (asks(&self.folder).join(PENDING), asks(&self.folder).join("lock"));
        let what = "clearing a builder's last request for checks";
        ide_core::diag::unless_missing(what, &pending, std::fs::remove_file(&pending));
        ide_core::diag::unless_missing(what, &lock, std::fs::remove_dir(&lock));
        self.state().checks = Some(checks);
        self.shared.changed.notify_all();
    }

    /// The turn is over: no request counts any more, and a running check stops.
    pub(super) fn close(&self) {
        let running = {
            let mut state = self.state();
            state.checks = None;
            state.running.clone()
        };
        if let Some(cancel) = running {
            cancel.cancel();
        }
    }

    /// No turn follows: the thread ends.
    pub(super) fn end(&self) {
        self.state().ended = true;
        self.close();
        self.shared.changed.notify_all();
    }

    /// Waits until no check runs, so none writes in the worktree while the work after a turn reads it.
    pub(super) fn quiet(&self) {
        let state = self.state();
        let waited = self
            .shared
            .changed
            .wait_timeout_while(state, QUIET, |state| state.running.is_some())
            .unwrap_or_else(PoisonError::into_inner);
        if waited.1.timed_out() {
            ide_core::diag::report("stopping a builder's check", "it still runs");
        }
    }
}
