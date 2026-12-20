//! Jobs for one lane that keep their order when it is full: a refused job and every later one wait here and go to the
//! lane from the timer thread, so the caller, often a UI callback, never runs a write itself.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::{Job, Lane, Refused};
use crate::sync::LockIgnoringPoison;

/// How long held jobs wait before they ask the lane again.
const RETRY: Duration = Duration::from_millis(50);

/// How often held jobs ask a lane that has no threads, about 30 s, before the timer thread runs them itself. On a full
/// lane they wait on, as the jobs it took before them have yet to run.
const TRIES: u32 = 600;

/// A queue in front of a lane that keeps its jobs' order through refusals.
#[derive(Clone)]
pub struct InOrder {
    lane: &'static Lane,
    held: Arc<Mutex<Held>>,
}

#[derive(Default)]
struct Held {
    jobs: VecDeque<Job>,
    retrying: bool,
    /// How often the lane had no thread in a row.
    tries: u32,
}

impl InOrder {
    pub fn new(lane: &'static Lane) -> InOrder {
        InOrder {
            lane,
            held: Arc::default(),
        }
    }

    /// Runs `job` on the lane after every job given before it.
    pub fn run(&self, job: impl FnOnce() + Send + 'static) {
        self.held.lock_ignoring_poison().jobs.push_back(Box::new(job));
        self.hand_over();
    }

    /// How many jobs wait here for room on the lane.
    pub fn held(&self) -> usize {
        self.held.lock_ignoring_poison().jobs.len()
    }

    fn hand_over(&self) {
        let mut held = self.held.lock_ignoring_poison();
        if held.retrying {
            return;
        }
        while let Some(job) = held.jobs.pop_front() {
            if let Err((refused, job)) = self.lane.offer(job) {
                held.jobs.push_front(job);
                held.retrying = true;
                held.tries = match refused {
                    Refused::Stopped => held.tries + 1,
                    Refused::Full => 0,
                };
                drop(held);
                let again = self.clone();
                crate::timer::after(RETRY, move || again.retry());
                return;
            }
            held.tries = 0;
        }
    }

    fn retry(&self) {
        let given_up = {
            let mut held = self.held.lock_ignoring_poison();
            if held.tries < TRIES {
                None
            } else {
                held.tries = 0;
                held.jobs.pop_front()
            }
        };
        if let Some(job) = given_up {
            super::contained(job);
        }
        self.held.lock_ignoring_poison().retrying = false;
        self.hand_over();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Barrier;
    use std::sync::mpsc::channel;

    use super::*;

    #[test]
    fn jobs_refused_by_a_full_lane_run_later_in_the_order_given_and_never_on_the_caller() {
        static LANE: Lane = Lane::new("test-in-order", 1, 1);
        let queue = InOrder::new(&LANE);
        let gate = Arc::new(Barrier::new(2));
        let (started, running) = channel();
        let held = gate.clone();
        queue.run(move || {
            started.send(()).unwrap();
            held.wait();
        });
        running.recv_timeout(Duration::from_secs(5)).unwrap();
        let caller = std::thread::current().id();
        let (tx, rx) = channel();
        for n in 0..20 {
            let tx = tx.clone();
            queue.run(move || tx.send((n, std::thread::current().id())).unwrap());
        }
        assert!(queue.held() >= 19, "one job fits the lane, the rest wait here");
        assert!(rx.try_recv().is_err(), "nothing ran while the lane was blocked");
        gate.wait();
        for n in 0..20 {
            let (got, on) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(got, n);
            assert_ne!(on, caller);
        }
        assert_eq!(queue.held(), 0);
    }

    #[test]
    fn a_job_never_overtakes_those_a_full_lane_took_before_it_however_long_they_wait() {
        static LANE: Lane = Lane::new("test-in-order-long", 1, 1);
        let queue = InOrder::new(&LANE);
        let gate = Arc::new(Barrier::new(2));
        let (started, running) = channel();
        let held = gate.clone();
        queue.run(move || {
            started.send(()).unwrap();
            held.wait();
        });
        running.recv_timeout(Duration::from_secs(5)).unwrap();
        let (tx, rx) = channel();
        for n in 0..3 {
            let tx = tx.clone();
            queue.run(move || tx.send(n).unwrap());
        }
        for _ in 0..=TRIES {
            queue.retry();
        }
        assert_eq!(queue.held(), 2, "they wait for the one the lane holds");
        assert!(rx.try_recv().is_err());
        gate.wait();
        for n in 0..3 {
            assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), n);
        }
    }
}
