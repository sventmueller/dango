//! What ending the server would stop (E450), with "nobody can tell" as an answer of its own (E454), and the gate that
//! keeps new work out between that look and the server's end: while a restart is reserved, the calls that begin work
//! wait at their connections, so each runs either on this server or, asked again under its id, on the next.

use std::sync::mpsc::Receiver;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use ide_core::{IgnoringPoison, LockRepairing};
use ide_session::{Command, HandleCall};
use ide_wire::{Call, Refusal, Status, capability, refusal};

use crate::hub::Hub;

/// How long a look at everything that runs may take, below the 5 seconds a client waits for its answer.
pub(crate) const LOOK: Duration = Duration::from_secs(4);

/// How long the status waits for what each part of the server knows right now (E472).
const GLANCE: Duration = Duration::from_millis(500);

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

/// Whether `call` may begin work, or change a session so that its order among such calls matters.
pub(crate) fn begins_work(call: &Call) -> bool {
    match call {
        Call::StartSession { .. }
        | Call::OpenTerminal { .. }
        | Call::OpenTab(_)
        | Call::StartTab { .. }
        | Call::CreateWorkspace(_)
        | Call::TrustWorkspace { .. } => true,
        Call::Session { command, .. } => (command.read::<Command>()).is_ok_and(|command| !command.reads()),
        Call::Addon { addon, call } => match addon.as_str() {
            capability::ORDERS => true,
            capability::PHONE => crate::bridge::is_command(call),
            _ => false,
        },
        Call::SessionHandle { call, .. } => (call.read::<HandleCall>()).is_ok_and(|call| !call.reads()),
        _ => false,
    }
}

impl Hub {
    /// Leave for work that begins now; waits while a restart is decided, so never on a thread that decision asks.
    pub(crate) fn enter(&self) -> Admitted {
        self.gate().enter()
    }

    /// What ending the server would stop, without the running orders: agent sessions that work and coding agents in
    /// front of its terminals. Asks the agents' thread, so never on a thread it waits for.
    pub fn running_work(&self) -> Running {
        self.work_until(Instant::now() + LOOK)
    }

    /// Asks the agents' thread which sessions work.
    fn ask_work(&self) -> Receiver<Vec<String>> {
        let (tell, heard) = std::sync::mpsc::channel();
        self.agents().working(Box::new(move |names| {
            let _ = tell.send(names);
        }));
        heard
    }

    fn work_until(&self, until: Instant) -> Running {
        self.work_told(&self.ask_work(), until)
    }

    fn work_told(&self, heard: &Receiver<Vec<String>>, until: Instant) -> Running {
        let left = until.saturating_duration_since(Instant::now());
        let mut running = Running::default();
        running.add(heard.recv_timeout(left.min(self.agents().patience())).ok());
        running.add(Some(self.terminals().agents_in_front()));
        running
    }

    /// What a restart would end, as far as the server can tell at once (E472): the agents that work, the agents in front
    /// in terminals and the running orders; a part that does not say within [`GLANCE`] and work that begins right now
    /// leave it unknown rather than hold up the answer. Never on a thread the parts run on.
    pub fn everything_running(&self) -> Running {
        let quiet = self.gate().is_quiet(Instant::now());
        let mut running = self.all_until(Instant::now() + GLANCE);
        running.unknown |= !quiet;
        running
    }

    fn all_until(&self, until: Instant) -> Running {
        let (orders, work) = (self.ask_running_orders(), self.ask_work());
        let mut running = self.work_told(&work, until);
        running.add(orders.map_or_else(
            || Some(Vec::new()),
            |orders| crate::factory::orders_until(&orders, until),
        ));
        running
    }

    /// Keeps new work out and agrees to a restart if nothing runs; what runs, or that nobody can tell, when it does
    /// not restart and work goes on.
    pub(crate) fn reserve_restart(&self) -> Result<(), Running> {
        let until = Instant::now() + LOOK;
        let Some(reserved) = self.gate().reserve(until) else {
            return Err(Running {
                unknown: true,
                ..self.all_until(until)
            });
        };
        let running = self.all_until(until);
        if !running.is_idle() {
            return Err(running);
        }
        reserved.keep();
        Ok(())
    }
}

#[cfg(test)]
mod tests;
