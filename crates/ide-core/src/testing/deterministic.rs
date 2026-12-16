//! A test's own time and order of work (E354): a clock that moves only when the test moves it, timers on that clock and
//! a run queue whose order a seed decides, all on the test's thread. A test that runs under [`deterministic`] runs once
//! per seed; a failure names its seed, which `SCHEDULE_SEED` brings back with `SCHEDULE_ITERATIONS=1`.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::timer::{Clock, Schedule};

/// The variable that names the first seed of a run of [`deterministic`] tests.
pub const SEED_VARIABLE: &str = "SCHEDULE_SEED";

/// The variable that says how many seeds, one after the other from the first, a [`deterministic`] test runs with.
pub const ITERATIONS_VARIABLE: &str = "SCHEDULE_ITERATIONS";

type Job = Box<dyn FnOnce() + Send>;

/// A clock that stands still until the test moves it on; its clones share its time.
#[derive(Debug, Clone)]
pub struct ManualClock {
    start: Instant,
    /// Nanoseconds since `start`.
    passed: Arc<AtomicU64>,
}

impl ManualClock {
    pub fn new() -> ManualClock {
        ManualClock {
            start: Instant::now(),
            passed: Arc::default(),
        }
    }

    /// The clock's time.
    pub fn now(&self) -> Instant {
        self.start + Duration::from_nanos(self.passed.load(Ordering::SeqCst))
    }

    /// Moves the time on by `by`.
    pub fn advance(&self, by: Duration) {
        self.passed.fetch_add(nanos(by), Ordering::SeqCst);
    }

    /// Moves the time on to `at`; a time before the clock's leaves it where it is, as a monotonic clock never goes back.
    pub fn advance_to(&self, at: Instant) {
        self.passed
            .fetch_max(nanos(at.saturating_duration_since(self.start)), Ordering::SeqCst);
    }
}

fn nanos(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
}

/// The guard of `mutex`; a poisoned one means a job or timer already failed the test.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(_) => panic!("a job of the test panicked while it held the run queue or its timers"),
    }
}

impl Default for ManualClock {
    fn default() -> ManualClock {
        ManualClock::new()
    }
}

impl Clock for ManualClock {
    fn now(&self) -> Instant {
        ManualClock::now(self)
    }
}

/// Jobs that wait until the test runs them on its own thread, each time the one a seed picks among those waiting; its
/// clones share the jobs and the seed's sequence.
#[derive(Clone)]
pub struct RunQueue(Arc<Mutex<Waiting>>);

struct Waiting {
    jobs: Vec<Job>,
    state: u64,
}

impl std::fmt::Debug for RunQueue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunQueue").field("waiting", &self.len()).finish()
    }
}

impl RunQueue {
    pub fn new(seed: u64) -> RunQueue {
        RunQueue(Arc::new(Mutex::new(Waiting {
            jobs: Vec::new(),
            state: seed,
        })))
    }

    /// Adds `job` to those waiting.
    pub fn push(&self, job: impl FnOnce() + Send + 'static) {
        locked(&self.0).jobs.push(Box::new(job));
    }

    /// Runs the job the seed picks next; whether there was one. The job may add more.
    pub fn run_one(&self) -> bool {
        let job = {
            let mut waiting = locked(&self.0);
            if waiting.jobs.is_empty() {
                return false;
            }
            let len = waiting.jobs.len();
            let at = below(&mut waiting.state, len);
            waiting.jobs.remove(at)
        };
        job();
        true
    }

    /// Runs jobs until none waits, those they add included; how many ran.
    pub fn run_until_idle(&self) -> usize {
        let mut ran = 0;
        while self.run_one() {
            ran += 1;
        }
        ran
    }

    pub fn len(&self) -> usize {
        locked(&self.0).jobs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The next number of splitmix64 from `state`, below `n`.
fn below(state: &mut u64, n: usize) -> usize {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    usize::try_from(z % n as u64).unwrap_or(0)
}

/// The context of one run of a test: a manual clock, timers on it and a seeded run queue.
#[derive(Debug, Clone)]
pub struct Deterministic {
    seed: u64,
    clock: ManualClock,
    queue: RunQueue,
    timers: Arc<Mutex<Schedule>>,
}

impl Deterministic {
    pub fn new(seed: u64) -> Deterministic {
        Deterministic {
            seed,
            clock: ManualClock::new(),
            queue: RunQueue::new(seed),
            timers: Arc::default(),
        }
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    pub fn clock(&self) -> &ManualClock {
        &self.clock
    }

    pub fn queue(&self) -> &RunQueue {
        &self.queue
    }

    /// Queues `job` as another thread's work.
    pub fn spawn(&self, job: impl FnOnce() + Send + 'static) {
        self.queue.push(job);
    }

    /// Queues `job` once the clock passed `delay` from now, as `timer::after` does on the system's clock.
    pub fn after(&self, delay: Duration, job: impl FnOnce() + Send + 'static) {
        locked(&self.timers).add(&self.clock, delay, job);
    }

    /// Moves the clock on by `by`, deadline by deadline; the timers due at each go to the queue together, in their
    /// order, as one timer thread fires them.
    pub fn advance(&self, by: Duration) {
        let end = self.clock.now() + by;
        while let Some(at) = self.next_deadline().filter(|at| *at <= end) {
            self.clock.advance_to(at);
            self.queue_due();
        }
        self.clock.advance_to(end);
    }

    /// Runs the queue until it is idle, then moves the clock to the next deadline and runs again, until neither jobs nor
    /// timers wait; how many jobs ran.
    pub fn settle(&self) -> usize {
        let mut ran = self.queue.run_until_idle();
        while let Some(at) = self.next_deadline() {
            self.clock.advance_to(at);
            self.queue_due();
            ran += self.queue.run_until_idle();
        }
        ran
    }

    fn next_deadline(&self) -> Option<Instant> {
        locked(&self.timers).next_deadline()
    }

    fn queue_due(&self) {
        let due = locked(&self.timers).take_due(&self.clock);
        if !due.is_empty() {
            self.queue.push(move || due.into_iter().for_each(|fire| fire()));
        }
    }
}

/// Runs `test` with a fresh [`Deterministic`] for each of `iterations` seeds, or as many as `SCHEDULE_ITERATIONS` says,
/// from `SCHEDULE_SEED` on, 0 without it; a failure names the seed that brings it back.
#[track_caller]
pub fn deterministic(iterations: u64, mut test: impl FnMut(&Deterministic)) {
    let first = number(SEED_VARIABLE).unwrap_or(0);
    let iterations = number(ITERATIONS_VARIABLE).unwrap_or(iterations);
    run_seeds(first, iterations, &mut test);
}

/// Runs `test` for the seeds from `first` on, `iterations` of them.
#[track_caller]
fn run_seeds(first: u64, iterations: u64, test: &mut dyn FnMut(&Deterministic)) {
    for n in 0..iterations {
        let seed = first.wrapping_add(n);
        let cx = Deterministic::new(seed);
        if let Err(panic) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| test(&cx))) {
            let why = panic
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| panic.downcast_ref::<&str>().copied())
                .unwrap_or("a panic");
            panic!("failed with {SEED_VARIABLE}={seed} {ITERATIONS_VARIABLE}=1: {why}");
        }
    }
}

#[track_caller]
fn number(variable: &str) -> Option<u64> {
    let value = std::env::var(variable).ok()?;
    match value.parse() {
        Ok(n) => Some(n),
        Err(_) => panic!("{variable}={value} is no number"),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    /// The order in which a queue of `seed` runs ten jobs pushed in order.
    fn order(seed: u64) -> Vec<u32> {
        let queue = RunQueue::new(seed);
        let (tx, rx) = channel();
        for n in 0..10 {
            let tx = tx.clone();
            queue.push(move || tx.send(n).unwrap());
        }
        assert_eq!(queue.run_until_idle(), 10);
        rx.try_iter().collect()
    }

    #[test]
    fn the_same_seed_gives_the_same_order_and_seeds_differ() {
        assert_eq!(order(7), order(7));
        let orders: std::collections::BTreeSet<Vec<u32>> = (0..8).map(order).collect();
        assert!(orders.len() > 1, "eight seeds, one order");
        let mut sorted = order(3);
        sorted.sort_unstable();
        assert_eq!(sorted, (0..10).collect::<Vec<_>>(), "every job runs once");
    }

    #[test]
    fn jobs_a_job_adds_run_too() {
        let queue = RunQueue::new(1);
        let (tx, rx) = channel();
        let inner = queue.clone();
        queue.push(move || inner.push(move || tx.send("inner").unwrap()));
        assert_eq!(queue.run_until_idle(), 2);
        assert_eq!(rx.try_recv(), Ok("inner"));
    }

    #[test]
    fn timers_wait_for_the_clock_and_settle_moves_it_to_each_deadline() {
        let cx = Deterministic::new(5);
        let start = cx.clock().now();
        let (tx, rx) = channel();
        for (delay, name) in [(30, "late"), (10, "early"), (10, "early too")] {
            let tx = tx.clone();
            cx.after(Duration::from_millis(delay), move || tx.send(name).unwrap());
        }
        cx.advance(Duration::from_millis(9));
        assert_eq!(cx.queue().run_until_idle(), 0, "nothing is due");
        cx.advance(Duration::from_millis(1));
        cx.queue().run_until_idle();
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), ["early", "early too"]);
        cx.settle();
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), ["late"]);
        assert_eq!(cx.clock().now() - start, Duration::from_millis(30));
    }

    #[test]
    fn a_failure_names_its_seed() {
        let failed = std::panic::catch_unwind(|| {
            run_seeds(0, 4, &mut |cx| assert!(cx.seed() < 2, "seed {}", cx.seed()));
        });
        let message = failed.unwrap_err().downcast::<String>().unwrap();
        assert!(message.contains("SCHEDULE_SEED=2 SCHEDULE_ITERATIONS=1"), "{message}");
        assert!(message.contains("seed 2"), "{message}");
    }
}
