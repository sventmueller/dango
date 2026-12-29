//! A move of the central workspace under way, as far as it is not on the disk.

use std::sync::{Condvar, Mutex, MutexGuard};

use ide_central::carry::Arrived;
use ide_core::LockRepairing;

/// How far the one here came on its way to another server.
#[derive(Debug, Clone, Default)]
pub(crate) struct Progress {
    /// The id of the move.
    pub(crate) id: String,
    pub(crate) runs: bool,
    pub(crate) bytes: Option<u64>,
    pub(crate) sent: u64,
    pub(crate) problem: Option<String>,
}

/// What comes here by the move `id`.
pub(crate) struct Coming {
    pub(crate) id: String,
    pub(crate) arrived: Arrived,
    /// The file whose pieces come, which lies nowhere else before it is sealed.
    pub(crate) file: Option<File>,
}

pub(crate) struct File {
    pub(crate) name: String,
    pub(crate) size: u64,
    pub(crate) hash: String,
    pub(crate) content: Vec<u8>,
}

#[derive(Default)]
pub(crate) struct Moving {
    progress: Mutex<Progress>,
    coming: Mutex<Option<Coming>>,
    /// Told when one here is not on its way any more.
    ended: Condvar,
}

impl Moving {
    pub(crate) fn progress(&self) -> MutexGuard<'_, Progress> {
        self.progress.lock_repairing("how far a move came", |_| {})
    }

    /// Notes how the way of the move `id` ended, unless another one is under way by now.
    pub(crate) fn end(&self, id: &str, problem: Option<String>) {
        let mut progress = self.progress();
        if progress.id == id {
            progress.runs = false;
            progress.problem = problem;
        }
        drop(progress);
        self.ended.notify_all();
    }

    /// Waits up to `limit` until nothing is on its way, for tests; how that ended.
    #[cfg(test)]
    pub(crate) fn wait_ended(&self, limit: std::time::Duration) -> Progress {
        use ide_core::IgnoringPoison;
        let waited = (self.ended).wait_timeout_while(self.progress(), limit, |progress| progress.runs);
        let progress = waited.ignoring_poison().0;
        assert!(!progress.runs, "it is still on its way");
        progress.clone()
    }

    pub(crate) fn coming(&self) -> MutexGuard<'_, Option<Coming>> {
        self.coming
            .lock_repairing("what a move brings", |coming| *coming = None)
    }
}
