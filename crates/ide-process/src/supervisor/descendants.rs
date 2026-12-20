//! What the agents of a supervisor started, for the record of processes a crash would leave behind.

use std::sync::{Arc, Weak};

use ide_core::{LockRepairing, ProcessId};

use super::repair::Locked;
use super::{Shared, Supervisor};

/// A supervisor that may be gone, for a listener on it that must not keep it.
pub(crate) struct WeakSupervisor(Weak<Shared>);

impl WeakSupervisor {
    pub(crate) fn upgrade(&self) -> Option<Supervisor> {
        self.0.upgrade().map(|register| Supervisor { register })
    }
}

impl Supervisor {
    pub(crate) fn downgrade(&self) -> WeakSupervisor {
        WeakSupervisor(Arc::downgrade(&self.register))
    }

    /// The processes below agent `id` as the last look at them found them; none for another process.
    pub(crate) fn descendants(&self, id: ProcessId) -> Vec<u32> {
        let tree = self.register.0.locked().agent_trees.get(&id).cloned();
        tree.map_or_else(Vec::new, |tree| {
            let tree = tree.lock_repairing("the processes below an agent", |_| {});
            tree.pids().filter_map(|pid| u32::try_from(pid).ok()).collect()
        })
    }
}
