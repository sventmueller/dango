//! What the hub finds running before the server ends, and the restart it agrees to where nothing does (E450, E454).

use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use super::Hub;
use crate::factory;
use crate::restart_gate::{Admitted, Running};

/// How long a look at everything that runs may take, below the 5 seconds a client waits for its answer.
pub(crate) const LOOK: Duration = Duration::from_secs(4);

/// How long the status waits for what each part of the server knows right now.
const GLANCE: Duration = Duration::from_millis(500);

impl Hub {
    /// Leave for work that begins now; waits while a restart is decided, so never on a thread that decision asks.
    pub(crate) fn enter(&self) -> Admitted {
        self.gate.enter()
    }

    /// What ending the server would stop, without the running orders: agent sessions that work, coding agents in
    /// front of its terminals and scripts of automations. Asks the agents' thread, so never on a thread it waits for.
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
        running.add(Some(self.automations.scripts()));
        running.add(Some(self.central().talking.working()));
        running
    }

    /// What a restart would end, as far as the server can tell at once: the agents that work, the agents in front in
    /// terminals and the running orders; a part that does not say within [`GLANCE`] and work that begins right now
    /// leave it unknown rather than hold up the answer. Never on a thread the parts run on.
    pub fn everything_running(&self) -> Running {
        let quiet = self.gate.is_quiet(Instant::now());
        let mut running = self.all_until(Instant::now() + GLANCE);
        running.unknown |= !quiet;
        running
    }

    /// The orders by name that run or hold a session of Codex open, none if the factory does not say in time. Never on a
    /// thread the factory runs on.
    pub(crate) fn running_or_open_orders(&self) -> Option<Vec<String>> {
        let orders = self.factory.ask_running_or_open();
        orders.map_or_else(
            || Some(Vec::new()),
            |orders| factory::orders_until(&orders, Instant::now() + LOOK),
        )
    }

    fn all_until(&self, until: Instant) -> Running {
        let (orders, work) = (self.factory.ask_running(), self.ask_work());
        let mut running = self.work_told(&work, until);
        running.add(orders.map_or_else(|| Some(Vec::new()), |orders| factory::orders_until(&orders, until)));
        running
    }

    /// Keeps new work out and agrees to a restart if nothing runs; what runs, or that nobody can tell, when it does
    /// not restart and work goes on.
    pub(crate) fn reserve_restart(&self) -> Result<(), Running> {
        let until = Instant::now() + LOOK;
        let Some(reserved) = self.gate.reserve(until) else {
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
