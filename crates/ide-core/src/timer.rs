//! One thread for every deadline of the app's crates, so that waiting for a deadline costs no thread of its own.

use std::collections::BTreeMap;
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use crate::sync::{IgnoringPoison, LockRepairing};

type Fire = Box<dyn FnOnce() + Send>;

/// Where the timers read the time: the system's clock in the app, a clock a test moves by hand in a test.
pub trait Clock: Send + Sync {
    fn now(&self) -> Instant;
}

/// The system's monotonic clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// Deadlines with what to call at each, in the order of their deadlines and, at the same deadline, of their adding.
#[derive(Default)]
pub struct Schedule {
    due: BTreeMap<(Instant, u64), Fire>,
    next: u64,
}

impl std::fmt::Debug for Schedule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Schedule").field("waiting", &self.due.len()).finish()
    }
}

impl Schedule {
    /// Adds `fire` to be called once `delay` passed from what `clock` says now.
    pub fn add(&mut self, clock: &dyn Clock, delay: Duration, fire: impl FnOnce() + Send + 'static) {
        let at = clock.now().checked_add(delay).unwrap_or_else(|| far_future(clock));
        self.next += 1;
        self.due.insert((at, self.next), Box::new(fire));
    }

    /// Takes out what is due by what `clock` says now, in order.
    pub fn take_due(&mut self, clock: &dyn Clock) -> Vec<Box<dyn FnOnce() + Send>> {
        let now = clock.now();
        let due: Vec<(Instant, u64)> = self.due.range(..=(now, u64::MAX)).map(|(key, _)| *key).collect();
        due.iter().filter_map(|key| self.due.remove(key)).collect()
    }

    /// The earliest deadline still waiting.
    pub fn next_deadline(&self) -> Option<Instant> {
        self.due.keys().next().map(|(at, _)| *at)
    }

    pub fn len(&self) -> usize {
        self.due.len()
    }

    pub fn is_empty(&self) -> bool {
        self.due.is_empty()
    }

    fn take_all(&mut self) -> Vec<Fire> {
        std::mem::take(&mut self.due).into_values().collect()
    }
}

#[derive(Default)]
struct Timers {
    schedule: Schedule,
    running: bool,
}

struct Shared {
    timers: Mutex<Timers>,
    changed: Condvar,
}

impl Shared {
    /// The timers; after a panic under the lock, `served` says whether a thread still serves them, which only the
    /// timer thread knows of itself, so that the next `after` starts one when none does.
    fn timers(&self, served: bool) -> MutexGuard<'_, Timers> {
        self.timers.lock_repairing("timers", |timers| timers.running = served)
    }
}

fn shared() -> &'static Shared {
    static SHARED: OnceLock<Shared> = OnceLock::new();
    SHARED.get_or_init(|| Shared {
        timers: Mutex::default(),
        changed: Condvar::new(),
    })
}

/// Calls `fire` on the timer thread once `delay` has passed. Without a timer thread, as when the system has no
/// thread left, `fire` runs at once, so that whoever waits for the deadline still hears of it.
///
/// ```
/// use std::sync::mpsc::channel;
/// use std::time::{Duration, Instant};
///
/// let (tx, rx) = channel();
/// let start = Instant::now();
/// ide_core::timer::after(Duration::from_millis(20), move || tx.send(Instant::now()).unwrap());
/// assert!(rx.recv().unwrap() - start >= Duration::from_millis(20));
/// ```
pub fn after(delay: Duration, fire: impl FnOnce() + Send + 'static) {
    let shared = shared();
    let start = {
        let mut timers = shared.timers(false);
        timers.schedule.add(&SystemClock, delay, fire);
        !std::mem::replace(&mut timers.running, true)
    };
    shared.changed.notify_all();
    if start && let Err(unstarted) = crate::thread::detach("timer", || run(&SystemClock)) {
        crate::diag::report("timer", &unstarted.error);
        let fired: Vec<Fire> = {
            let mut timers = shared.timers(false);
            timers.running = false;
            timers.schedule.take_all()
        };
        for fire in fired {
            crate::panic::contained(fire);
        }
    }
}

fn far_future(clock: &dyn Clock) -> Instant {
    clock.now() + Duration::from_secs(100 * 365 * 24 * 3600)
}

fn run(clock: &dyn Clock) {
    let shared = shared();
    let mut timers = shared.timers(true);
    loop {
        let fired = timers.schedule.take_due(clock);
        if !fired.is_empty() {
            drop(timers);
            for fire in fired {
                crate::panic::contained(fire);
            }
            timers = shared.timers(true);
            continue;
        }
        timers = match timers.schedule.next_deadline() {
            Some(at) => {
                let wait = at.saturating_duration_since(clock.now());
                shared.changed.wait_timeout(timers, wait).ignoring_poison().0
            }
            None => shared.changed.wait(timers).ignoring_poison(),
        };
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    #[test]
    fn timers_fire_in_the_order_of_their_deadlines_and_of_their_adding() {
        let clock = crate::testing::ManualClock::new();
        let mut schedule = Schedule::default();
        let (tx, rx) = channel();
        for (delay, name) in [(60, "late"), (10, "early"), (30, "middle"), (10, "early too")] {
            let tx = tx.clone();
            schedule.add(&clock, Duration::from_millis(delay), move || tx.send(name).unwrap());
        }
        assert!(schedule.take_due(&clock).is_empty());
        assert_eq!(schedule.next_deadline(), Some(clock.now() + Duration::from_millis(10)));
        clock.advance(Duration::from_millis(30));
        schedule.take_due(&clock).into_iter().for_each(|fire| fire());
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), ["early", "early too", "middle"]);
        clock.advance(Duration::from_millis(29));
        assert!(schedule.take_due(&clock).is_empty(), "a millisecond early");
        clock.advance(Duration::from_millis(1));
        schedule.take_due(&clock).into_iter().for_each(|fire| fire());
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), ["late"]);
        assert!(schedule.is_empty());
    }

    #[test]
    fn the_timer_thread_fires_on_the_systems_clock() {
        let (tx, rx) = channel();
        for (delay, name) in [(100, "late"), (0, "early")] {
            let tx = tx.clone();
            after(Duration::from_millis(delay), move || tx.send(name).unwrap());
        }
        let order: Vec<&str> = (0..2)
            .map(|_| rx.recv_timeout(Duration::from_secs(5)).unwrap())
            .collect();
        assert_eq!(order, ["early", "late"]);
    }

    #[test]
    fn a_panicking_timer_leaves_the_others_running() {
        after(Duration::ZERO, || panic!("a timer that panics"));
        let (tx, rx) = channel();
        after(Duration::from_millis(5), move || tx.send(()).unwrap());
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
    }

    #[test]
    fn timers_fire_after_a_panic_left_them_claimed_by_no_thread() {
        let shared = shared();
        let _ = std::thread::spawn(|| {
            let mut timers = shared.timers.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            timers.running = true;
            panic!("poison the timers");
        })
        .join();
        let (tx, rx) = channel();
        after(Duration::from_millis(5), move || tx.send(()).unwrap());
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(!shared.timers.is_poisoned());
    }
}
