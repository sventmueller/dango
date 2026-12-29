//! The conversation with the central agent as the server holds it open, and the run of the agent under way.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use ide_central::drafts::Drafts;
use ide_central::history::History;
use ide_central::memory::Memory;
use ide_central::plans::Plans;
use ide_central::seal::Vault;
use ide_central::sources::Sources;
use ide_core::{Cancel, LockRepairing};
use ide_wire::Refusal;

pub(crate) struct Kept {
    /// Where all of it lies.
    pub(crate) vault: Arc<Vault>,
    pub(crate) history: History,
    pub(crate) memory: Memory,
    pub(crate) sources: Sources,
    pub(crate) drafts: Drafts,
    pub(crate) plans: Plans,
    /// When what is too old was dropped last, in seconds since 1970.
    pub(crate) pruned: u64,
    /// Before when it is not tried again to begin anew, as the summary failed.
    pub(crate) rests: u64,
}

/// One time the agent works, until it has nothing more to answer.
#[derive(Clone)]
pub(crate) struct Run {
    number: u64,
    pub(crate) cancel: Cancel,
}

/// The conversation of a server's central workspace.
#[derive(Default)]
pub(crate) struct Talking {
    kept: Mutex<Option<Kept>>,
    /// The run under way with the name of its agent.
    running: Mutex<Option<(Run, String)>>,
    /// The number of the latest run; what an earlier one still brings counts for nothing.
    latest: AtomicU64,
    /// Held while the user decides on a card, as each counts once.
    pub(crate) deciding: Mutex<()>,
    /// The reports being written, by name.
    reports: Mutex<Vec<(String, Cancel)>>,
    /// Why it could not be opened, as it was reported last.
    pub(crate) trouble: Mutex<Option<String>>,
    /// Whether it takes speech where the build has that switched off.
    #[cfg(test)]
    pub(crate) speaks: std::sync::atomic::AtomicBool,
}

/// Why a run ends before its answer.
#[derive(Debug)]
pub(crate) enum Halt {
    /// The user stopped it or cleared the conversation.
    Stopped,
    Failed(String),
}

impl From<Refusal> for Halt {
    fn from(why: Refusal) -> Halt {
        Halt::Failed(why.reason)
    }
}

impl Talking {
    pub(crate) fn kept(&self) -> MutexGuard<'_, Option<Kept>> {
        self.kept.lock_repairing("the central conversation", |_| {})
    }

    /// Whether the user can speak with the agent.
    pub(crate) fn takes_speech(&self) -> bool {
        #[cfg(test)]
        if self.speaks.load(Ordering::SeqCst) {
            return true;
        }
        ide_central::speech::IS_ON
    }

    pub(crate) fn running(&self) -> MutexGuard<'_, Option<(Run, String)>> {
        self.running.lock_repairing("the central agent at work", |_| {})
    }

    /// The names of what works, for whoever wants to end the server.
    pub(crate) fn working(&self) -> Vec<String> {
        let reports = self.reports();
        let names = reports.iter().map(|(name, _)| name);
        self.running()
            .iter()
            .map(|(_, name)| name)
            .chain(names)
            .cloned()
            .collect()
    }

    pub(crate) fn reports(&self) -> MutexGuard<'_, Vec<(String, Cancel)>> {
        self.reports.lock_repairing("the reports being written", |_| {})
    }

    /// Begins a run, unless one is under way that goes on with whatever came meanwhile.
    pub(crate) fn begin(&self, name: String) -> Option<Run> {
        let mut running = self.running();
        if running.is_some() {
            return None;
        }
        let run = Run {
            number: self.latest.fetch_add(1, Ordering::SeqCst) + 1,
            cancel: Cancel::new(),
        };
        *running = Some((run.clone(), name));
        Some(run)
    }

    pub(crate) fn is_latest(&self, run: &Run) -> bool {
        self.latest.load(Ordering::SeqCst) == run.number
    }

    /// Ends the run under way; whether there was one.
    pub(crate) fn stop(&self) -> bool {
        let stopped = self.running().take();
        self.latest.fetch_add(1, Ordering::SeqCst);
        if let Some((run, _)) = &stopped {
            run.cancel.cancel();
        }
        stopped.is_some()
    }
}
