//! The lanes of phase 21 for blocking requests: each waits until `ide-cloud`'s scheduler lets its [`Priority`] go,
//! and its end tells the scheduler how long the next ones wait.

use std::collections::HashSet;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use ide_cloud::gate::Failure;
use ide_cloud::schedule::Scheduler;
use ide_cloud::{Counts, Priority, Stats};

/// The longest a waiting request sleeps before it looks again, so a request that a completion freed is not late.
const LOOK_AGAIN: Duration = Duration::from_millis(250);

struct Lanes {
    scheduler: Scheduler<u64>,
    /// Requests the scheduler let go whose threads have not taken their turn yet.
    released: HashSet<u64>,
    next: u64,
}

/// The queues of the requests of one database, shared by the threads that send them.
pub struct Pacer {
    lanes: Mutex<Lanes>,
    wake: Condvar,
}

impl Default for Pacer {
    fn default() -> Self {
        Pacer {
            lanes: Mutex::new(Lanes {
                scheduler: Scheduler::new(Instant::now()),
                released: HashSet::new(),
                next: 0,
            }),
            wake: Condvar::new(),
        }
    }
}

impl std::fmt::Debug for Pacer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pacer").finish_non_exhaustive()
    }
}

impl Pacer {
    fn lock(&self) -> MutexGuard<'_, Lanes> {
        self.lanes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `request` once its priority's turn came, and notes how it ended: the failure it reports, `None` when it
    /// went through.
    pub fn run<T>(&self, priority: Priority, request: impl FnOnce() -> (T, Option<Failure>)) -> T {
        self.wait_turn(priority);
        let (result, failure) = request();
        let mut lanes = self.lock();
        lanes.scheduler.finished(priority, failure, Instant::now());
        drop(lanes);
        self.wake.notify_all();
        result
    }

    fn wait_turn(&self, priority: Priority) {
        let mut lanes = self.lock();
        let ticket = lanes.next;
        lanes.next = lanes.next.wrapping_add(1);
        lanes.scheduler.push(priority, ticket, Instant::now());
        loop {
            let pump = lanes.scheduler.pump(Instant::now());
            let others = !pump.ready.is_empty();
            lanes.released.extend(pump.ready);
            if others {
                self.wake.notify_all();
            }
            if lanes.released.remove(&ticket) {
                return;
            }
            let wait = pump.wait.unwrap_or(LOOK_AGAIN).min(LOOK_AGAIN);
            lanes = self
                .wake
                .wait_timeout(lanes, wait)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Adds to the counts of `priority` what only the answer knows, such as the records saved.
    pub fn count(&self, priority: Priority, count: impl FnOnce(&mut Counts)) {
        count(self.lock().scheduler.counts(priority));
    }

    /// What the requests did so far, by priority.
    pub fn stats(&self) -> Stats {
        self.lock().scheduler.stats()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn requests_of_a_lane_are_paced_by_its_budget() {
        let pacer = Pacer::default();
        let started = Instant::now();
        for _ in 0..2 {
            pacer.run(Priority::Bulk, || ((), None));
        }
        assert!(
            started.elapsed() >= Duration::from_millis(1900),
            "bulk goes once every two seconds"
        );
        assert_eq!(pacer.stats().bulk.operations, 2);
    }

    #[test]
    fn a_busy_answer_holds_the_next_request_back() {
        let pacer = Pacer::default();
        pacer.run(Priority::Control, || ((), Some(Failure::Busy(Some(0.5)))));
        let started = Instant::now();
        pacer.run(Priority::Control, || ((), None));
        assert!(started.elapsed() >= Duration::from_millis(450));
        assert_eq!(pacer.stats().control.busy, 1);
    }

    #[test]
    fn threads_share_the_lanes_and_each_gets_its_turn() {
        let pacer = Arc::new(Pacer::default());
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let pacer = Arc::clone(&pacer);
                std::thread::spawn(move || pacer.run(Priority::Control, || (1, None)))
            })
            .collect();
        let sum: i32 = threads.into_iter().map(|thread| thread.join().unwrap_or(0)).sum();
        assert_eq!(sum, 4);
        assert_eq!(pacer.stats().control.operations, 4);
    }
}
