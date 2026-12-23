//! What ending the server would stop (E450), with "nobody can tell" as an answer of its own (E454), and the gate that
//! keeps new work out between that look and the server's end: while a restart is reserved, the calls that begin work
//! wait at their connections, so each runs either on this server or, asked again under its id, on the next.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use ide_core::{IgnoringPoison, LockRepairing};
use ide_wire::{Refusal, Status, refusal};

/// How long work stays out once the server agreed to end: longer than a Linux server takes to stop its
/// orders, so one that could not restart serves again.
const RESTART: Duration = Duration::from_secs(60);

/// What ending the server would stop.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Running {
    /// What runs, by name, each once.
    pub names: Vec<String>,
    /// Part of the server did not say in time what runs in it, so more may run than `names` tells.
    pub unknown: bool,
}

impl Running {
    /// Whether nothing runs for certain, so the server may end without asking.
    pub fn is_idle(&self) -> bool {
        self.names.is_empty() && !self.unknown
    }

    /// Takes in what another part of the server said runs in it, `None` where it did not say.
    pub fn add(&mut self, names: Option<Vec<String>>) {
        let Some(names) = names else {
            self.unknown = true;
            return;
        };
        for name in names {
            if !self.names.contains(&name) {
                self.names.push(name);
            }
        }
    }

    /// `status` with this in it.
    pub(crate) fn told_in(self, status: Status) -> Status {
        Status {
            running: self.names,
            unknown: self.unknown,
            ..status
        }
    }

    /// What kept the server from restarting, as it `refused` to; `None` for another refusal.
    pub fn told(refused: &Refusal) -> Option<Running> {
        refused.is(refusal::IN_USE).then(|| Running {
            names: refused.detail(refusal::WORK).unwrap_or_default(),
            unknown: refused.detail(refusal::UNSURE).unwrap_or(false),
        })
    }
}

impl From<Running> for Refusal {
    fn from(running: Running) -> Refusal {
        Refusal::in_use(running.names).with(refusal::UNSURE, running.unknown)
    }
}

#[derive(Default)]
struct State {
    /// The calls that may begin work and have not answered yet.
    under_way: usize,
    reserved: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    /// Every change under the lock is one step, so a panic leaves nothing to repair.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock_repairing("the restart's gate", |_| {})
    }

    fn release(&self) {
        self.lock().reserved = false;
        self.changed.notify_all();
    }

    /// Waits until no call that may begin work is under way, at the latest until `until`; whether none is.
    fn quiet<'a>(&self, mut state: MutexGuard<'a, State>, until: Instant) -> (MutexGuard<'a, State>, bool) {
        loop {
            if state.under_way == 0 {
                return (state, true);
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return (state, false);
            }
            (state, _) = self.changed.wait_timeout(state, left).ignoring_poison();
        }
    }
}

/// What lets work into the server, and closes while a restart is decided.
#[derive(Default)]
pub(crate) struct Gate(Arc<Shared>);

/// Leave to begin work, until it is dropped; whoever answers for the work drops it first, so a client that has its
/// answer finds the work counted.
pub(crate) struct Admitted(Arc<Shared>);

impl Drop for Admitted {
    fn drop(&mut self) {
        self.0.lock().under_way -= 1;
        self.0.changed.notify_all();
    }
}

/// A restart under decision, whose drop lets work in again.
pub(crate) struct Reserved(Option<Arc<Shared>>);

impl Drop for Reserved {
    fn drop(&mut self) {
        if let Some(shared) = self.0.take() {
            shared.release();
        }
    }
}

impl Reserved {
    /// Keeps work out while the server ends.
    pub(crate) fn keep(mut self) {
        if let Some(shared) = self.0.take() {
            ide_core::timer::after(RESTART, move || shared.release());
        }
    }
}

impl Gate {
    /// Leave to begin work, at once or when the restart under decision did not happen.
    pub(crate) fn enter(&self) -> Admitted {
        let mut state = self.0.lock();
        while state.reserved {
            state = self.0.changed.wait(state).ignoring_poison();
        }
        state.under_way += 1;
        Admitted(Arc::clone(&self.0))
    }

    /// Leave to begin work, `None` while a restart is decided.
    pub(crate) fn try_enter(&self) -> Option<Admitted> {
        let mut state = self.0.lock();
        if state.reserved {
            return None;
        }
        state.under_way += 1;
        Some(Admitted(Arc::clone(&self.0)))
    }

    /// Keeps new work out from now on; `None` when another restart is decided or work under way did not finish
    /// beginning by `until`.
    pub(crate) fn reserve(&self, until: Instant) -> Option<Reserved> {
        let mut state = self.0.lock();
        if state.reserved {
            return None;
        }
        state.reserved = true;
        let reserved = Reserved(Some(Arc::clone(&self.0)));
        let (state, quiet) = self.0.quiet(state, until);
        // Dropping the reservation takes the lock.
        drop(state);
        quiet.then_some(reserved)
    }

    /// Keeps new work out of a server that ends now.
    pub(crate) fn close(&self) {
        self.0.lock().reserved = true;
        Reserved(Some(Arc::clone(&self.0))).keep();
    }

    /// Whether no work is beginning, waiting until `until` for what is.
    pub(crate) fn is_quiet(&self, until: Instant) -> bool {
        let (state, quiet) = self.0.quiet(self.0.lock(), until);
        drop(state);
        quiet
    }
}
