//! Worker threads with a limit on waiting jobs, and code run so that a panic costs one result and not the app.

use std::io;
use std::sync::mpsc::{SyncSender, TrySendError};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub use crate::panic::contained;
use crate::sync::{IgnoringPoison, LockIgnoringPoison};

mod in_order;
mod serial;
mod timings;

pub use in_order::InOrder;
pub use serial::{Serial, SerialJob, Step, Unqueued, alone};
pub use timings::{BUCKETS, Spread, Timings};

type Job = Box<dyn FnOnce() + Send>;

struct Queued {
    at: Instant,
    job: Job,
}

/// Threads that run jobs one after the other, started by the first job. A job that panics ends only itself.
pub struct Lane {
    name: &'static str,
    workers: usize,
    capacity: usize,
    start: fn(),
    jobs: Mutex<Option<SyncSender<Queued>>>,
    clock: OnceLock<Arc<timings::Clock>>,
}

impl std::fmt::Debug for Lane {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lane").field("name", &self.name).finish_non_exhaustive()
    }
}

/// Why a lane took no job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// The lane already holds as many waiting jobs as it takes.
    Full,
    /// No thread runs the lane's jobs, because the system had none to give; a later job tries again.
    Stopped,
}

impl Lane {
    pub const fn new(name: &'static str, workers: usize, capacity: usize) -> Lane {
        Lane::with_start(name, workers, capacity, nothing)
    }

    /// A lane as `new` whose threads first call `start`, such as to set how urgent their work is.
    pub const fn with_start(name: &'static str, workers: usize, capacity: usize, start: fn()) -> Lane {
        Lane {
            name,
            workers,
            capacity,
            start,
            jobs: Mutex::new(None),
            clock: OnceLock::new(),
        }
    }

    /// How long the lane's jobs waited and ran so far, and how many wait now.
    pub fn timings(&self) -> Timings {
        self.clock().read()
    }

    fn clock(&self) -> &Arc<timings::Clock> {
        self.clock.get_or_init(Arc::default)
    }

    /// Queues `job`; `Full` when `capacity` jobs are already waiting, so the caller can drop or merge work instead
    /// of piling it up, and `Stopped` when no thread could be started for it.
    pub fn try_run(&self, job: impl FnOnce() + Send + 'static) -> Result<(), Refused> {
        self.try_run_with(Box::new(job), spawn)
    }

    /// Runs `work` on the lane and hands its result, or `None` after a panic, to `answer` there; refused as `try_run`.
    ///
    /// ```
    /// use std::sync::mpsc::channel;
    ///
    /// use ide_core::lane::Lane;
    ///
    /// static LANE: Lane = Lane::new("example", 1, 8);
    /// let (tx, rx) = channel();
    /// let failed = tx.clone();
    /// LANE.ask(|| 6 * 7, move |answer| tx.send(answer).unwrap()).unwrap();
    /// LANE.ask(|| -> i32 { panic!("lost") }, move |answer| failed.send(answer).unwrap()).unwrap();
    /// assert_eq!(rx.recv().unwrap(), Some(42));
    /// assert_eq!(rx.recv().unwrap(), None);
    /// ```
    pub fn ask<T>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
        answer: impl FnOnce(Option<T>) + Send + 'static,
    ) -> Result<(), Refused> {
        self.try_run(move || answer(contained(work)))
    }

    /// Runs `work` on the lane and waits for its result, or `None` after a panic, at most `budget`; past that the
    /// result goes to whatever [`Pending::then`] is given. Refused as `try_run`.
    ///
    /// ```
    /// use std::time::Duration;
    ///
    /// use ide_core::lane::{Answer, Lane};
    ///
    /// static LANE: Lane = Lane::new("example-within", 1, 8);
    /// let Ok(Answer::Now(answer)) = LANE.ask_within(Duration::from_secs(5), || 6 * 7) else { panic!() };
    /// assert_eq!(answer, Some(42));
    /// ```
    pub fn ask_within<T: Send + 'static>(
        &self,
        budget: Duration,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<Answer<T>, Refused> {
        let shared = Arc::new(Shared {
            slot: Mutex::new(Slot::Waiting),
            ready: Condvar::new(),
        });
        let theirs = Arc::clone(&shared);
        self.try_run(move || theirs.deliver(contained(work)))?;
        let deadline = Instant::now() + budget;
        let mut slot = shared.slot.lock_ignoring_poison();
        loop {
            match std::mem::replace(&mut *slot, Slot::Taken) {
                Slot::Done(answer) => return Ok(Answer::Now(answer)),
                other => *slot = other,
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            slot = shared.ready.wait_timeout(slot, left).ignoring_poison().0;
        }
        drop(slot);
        Ok(Answer::Later(Pending(shared)))
    }

    fn try_run_with(&self, job: Job, spawn: impl Fn(String, Job) -> io::Result<()>) -> Result<(), Refused> {
        self.offer_with(job, spawn).map_err(|(refused, _)| refused)
    }

    fn offer(&self, job: Job) -> Result<(), (Refused, Job)> {
        self.offer_with(job, spawn)
    }

    fn offer_with(&self, job: Job, spawn: impl Fn(String, Job) -> io::Result<()>) -> Result<(), (Refused, Job)> {
        let mut jobs = self.jobs.lock_ignoring_poison();
        if jobs.is_none() {
            *jobs = self.start_workers(spawn);
        }
        let Some(sender) = jobs.as_ref() else {
            return Err((Refused::Stopped, job));
        };
        let clock = self.clock();
        clock.queued();
        let refused = match sender.try_send(Queued {
            at: Instant::now(),
            job,
        }) {
            Ok(()) => return Ok(()),
            Err(TrySendError::Full(queued)) => (Refused::Full, queued.job),
            Err(TrySendError::Disconnected(queued)) => {
                *jobs = None;
                (Refused::Stopped, queued.job)
            }
        };
        clock.taken_back();
        Err(refused)
    }

    /// The lane's queue with its threads running, or `None` when not one of them started.
    fn start_workers(&self, spawn: impl Fn(String, Job) -> io::Result<()>) -> Option<SyncSender<Queued>> {
        let (tx, rx) = std::sync::mpsc::sync_channel::<Queued>(self.capacity);
        let rx = Arc::new(Mutex::new(rx));
        let mut started = 0;
        for n in 0..self.workers.max(1) {
            let rx = rx.clone();
            let start = self.start;
            let clock = self.clock().clone();
            let name = if self.workers <= 1 {
                self.name.to_string()
            } else {
                format!("{}-{n}", self.name)
            };
            let worker: Job = Box::new(move || {
                start();
                while let Ok(Ok(queued)) = rx.lock().map(|rx| {
                    crate::main_guard::blocking("a lane's next job");
                    rx.recv()
                }) {
                    run_queued(queued, &clock, &crate::timer::SystemClock);
                }
            });
            match spawn(name, worker) {
                Ok(()) => started += 1,
                Err(error) => crate::diag::report(&format!("lane {}", self.name), &error),
            }
        }
        (started > 0).then_some(tx)
    }
}

/// What `Lane::ask_within` got within its budget.
pub enum Answer<T> {
    /// The result came in time; `None` if the work panicked.
    Now(Option<T>),
    /// The work still runs.
    Later(Pending<T>),
}

/// The result of work that outlasted the wait for it.
pub struct Pending<T>(Arc<Shared<T>>);

impl<T> Pending<T> {
    /// Hands the result, or `None` after a panic, to `late`: on the lane once the work is done, or right here if it
    /// already is.
    pub fn then(self, late: impl FnOnce(Option<T>) + Send + 'static) {
        let mut slot = self.0.slot.lock_ignoring_poison();
        if let Slot::Done(answer) = std::mem::replace(&mut *slot, Slot::Taken) {
            drop(slot);
            return late(answer);
        }
        *slot = Slot::Late(Box::new(late));
    }
}

type Late<T> = Box<dyn FnOnce(Option<T>) + Send>;

struct Shared<T> {
    slot: Mutex<Slot<T>>,
    ready: Condvar,
}

enum Slot<T> {
    Waiting,
    Done(Option<T>),
    Late(Late<T>),
    Taken,
}

impl<T> Shared<T> {
    fn deliver(&self, answer: Option<T>) {
        let mut slot = self.slot.lock_ignoring_poison();
        if let Slot::Late(late) = std::mem::replace(&mut *slot, Slot::Taken) {
            drop(slot);
            return late(answer);
        }
        *slot = Slot::Done(answer);
        self.ready.notify_all();
    }
}

/// Runs `queued` on a worker thread and counts how long it waited and ran by `now`.
fn run_queued(queued: Queued, timings: &timings::Clock, now: &dyn crate::timer::Clock) {
    let taken = now.now();
    timings.taken(taken.saturating_duration_since(queued.at));
    let _ = contained(|| crate::pool::draining(queued.job));
    timings.ran(now.now().saturating_duration_since(taken));
}

fn spawn(name: String, worker: Job) -> io::Result<()> {
    std::thread::Builder::new().name(name).spawn(worker).map(drop)
}

fn nothing() {}

/// Writing the user's files, and the reads that must stay in order with those writes: a network volume that stops
/// answering may hold it for minutes. Previews and upkeep stay off it, so that they never hold up an explicit save.
pub static DISK: Lane = Lane::new("ide-disk", 1, 256);

/// Reading files the user opens or brings back, each independent of the others and of writes, a few at a time: one
/// file slow to come holds up neither the saves on `DISK` nor the reads of other files.
pub static READS: Lane = Lane::with_start("ide-reads", 3, 64, crate::priority::user_initiated);

/// What previews ask of the disk, such as whether their links lead anywhere: a preview walking a large folder holds up
/// neither opening nor saving.
pub static PREVIEW: Lane = Lane::with_start("ide-preview-disk", 2, 32, crate::priority::utility);

/// Upkeep of the app's own files: settings and state written behind, the record of the windows, pruning old logs.
/// Utility rather than background, as macOS throttles the disk access of background threads, which a quit waits for.
pub static UPKEEP: Lane = Lane::with_start("ide-upkeep", 1, 256, crate::priority::utility);

/// Computation off the main thread.
pub static WORK: Lane = Lane::new("ide-work", 3, 256);

#[cfg(test)]
mod tests {
    use std::sync::Barrier;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_panicking_job_ends_only_itself() {
        static LANE: Lane = Lane::new("test-panic", 1, 4);
        let (tx, rx) = channel();
        LANE.ask(|| panic!("in the job"), {
            let tx = tx.clone();
            move |r: Option<()>| tx.send(r.is_none()).unwrap()
        })
        .unwrap();
        LANE.ask(|| 7, move |r| tx.send(r == Some(7)).unwrap()).unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(5)).unwrap());
        assert!(rx.recv_timeout(Duration::from_secs(5)).unwrap());
    }

    fn refuse(_: String, _: Job) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::OutOfMemory))
    }

    #[test]
    fn a_lane_without_threads_refuses_and_starts_them_with_a_later_job() {
        static LANE: Lane = Lane::new("test-unstarted", 2, 4);
        assert_eq!(LANE.try_run_with(Box::new(|| ()), refuse), Err(Refused::Stopped));
        assert!(
            LANE.jobs.lock_ignoring_poison().is_none(),
            "nothing is kept of a start that failed"
        );
        let (tx, rx) = channel();
        LANE.ask(|| 7, move |r| tx.send(r).unwrap()).unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), Some(7));
    }

    #[test]
    fn a_lane_whose_threads_are_gone_says_so_instead_of_full() {
        static LANE: Lane = Lane::new("test-gone", 1, 4);
        let (tx, rx) = std::sync::mpsc::sync_channel::<Queued>(4);
        drop(rx);
        *LANE.jobs.lock_ignoring_poison() = Some(tx);
        assert_eq!(LANE.try_run(|| ()), Err(Refused::Stopped));
        LANE.try_run(|| ()).unwrap();
    }

    #[test]
    fn work_that_outlasts_the_wait_answers_later_and_a_panic_answers_none() {
        static LANE: Lane = Lane::new("test-within", 1, 4);
        let gate = Arc::new(Barrier::new(2));
        let held = gate.clone();
        let Ok(Answer::Later(pending)) = LANE.ask_within(Duration::from_millis(5), move || {
            held.wait();
            7
        }) else {
            panic!("the work waits for the gate");
        };
        let (tx, rx) = channel();
        pending.then(move |answer| tx.send(answer).unwrap());
        gate.wait();
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), Some(7));
        let Ok(Answer::Now(answer)) = LANE.ask_within(Duration::from_secs(5), || -> i32 { panic!("lost") }) else {
            panic!("a panic answers in time");
        };
        assert_eq!(answer, None);
    }

    #[test]
    fn a_result_that_comes_before_then_goes_to_it_right_away() {
        static LANE: Lane = Lane::new("test-within-done", 1, 4);
        let gate = Arc::new(Barrier::new(2));
        let held = gate.clone();
        let (done, finished) = channel();
        let Ok(Answer::Later(pending)) = LANE.ask_within(Duration::ZERO, move || {
            held.wait();
            8
        }) else {
            panic!("no budget waits for nothing");
        };
        gate.wait();
        LANE.try_run(move || done.send(()).unwrap()).unwrap();
        finished.recv_timeout(Duration::from_secs(5)).unwrap();
        let (tx, rx) = channel();
        pending.then(move |answer| tx.send(answer).unwrap());
        assert_eq!(rx.try_recv().unwrap(), Some(8), "then ran on the calling thread");
    }

    #[test]
    fn a_blocked_preview_holds_up_neither_opening_nor_saving() {
        let gate = Arc::new(Barrier::new(3));
        let (started, running) = channel();
        for _ in 0..2 {
            let (held, started) = (gate.clone(), started.clone());
            PREVIEW
                .try_run(move || {
                    started.send(()).unwrap();
                    held.wait();
                })
                .unwrap();
        }
        running.recv_timeout(Duration::from_secs(5)).unwrap();
        running.recv_timeout(Duration::from_secs(5)).unwrap();
        while PREVIEW.try_run(|| ()).is_ok() {}
        assert_eq!(PREVIEW.try_run(|| ()), Err(Refused::Full));
        let Ok(Answer::Now(read)) = READS.ask_within(Duration::from_secs(5), || "opened") else {
            panic!("the read runs beside the blocked preview");
        };
        assert_eq!(read, Some("opened"));
        let Ok(Answer::Now(saved)) = DISK.ask_within(Duration::from_secs(5), || "saved") else {
            panic!("the save runs beside the blocked preview");
        };
        assert_eq!(saved, Some("saved"));
        gate.wait();
    }

    #[cfg(target_vendor = "apple")]
    #[test]
    fn what_a_job_autoreleased_goes_with_the_job() {
        static LANE: Lane = Lane::new("test-pool", 1, 4);
        let (freed, heard) = channel();
        LANE.try_run(move || crate::pool::tests::autorelease(freed)).unwrap();
        assert_eq!(heard.recv_timeout(Duration::from_secs(5)), Ok(()));
    }

    #[test]
    fn a_job_waiting_behind_a_running_one_counts_as_waiting() {
        static LANE: Lane = Lane::new("test-timings", 1, 4);
        let gate = Arc::new(Barrier::new(2));
        let held = gate.clone();
        let (started, running) = channel();
        LANE.try_run(move || {
            started.send(()).unwrap();
            held.wait();
        })
        .unwrap();
        running.recv_timeout(Duration::from_secs(5)).unwrap();
        let (done, finished) = channel();
        LANE.try_run(move || done.send(()).unwrap()).unwrap();
        assert_eq!(LANE.timings().waiting, 1, "the second job waits behind the first");
        gate.wait();
        finished.recv_timeout(Duration::from_secs(5)).unwrap();
        let timings = LANE.timings();
        assert_eq!((timings.waiting, timings.waited.count), (0, 2));
    }

    #[test]
    fn waiting_and_running_are_counted_apart() {
        let clock = crate::testing::ManualClock::new();
        let counted = timings::Clock::default();
        let start = clock.now();
        let slow = clock.clone();
        let jobs = [
            (start, Box::new(move || slow.advance(Duration::from_millis(30))) as Job),
            (start + Duration::from_millis(10), Box::new(|| ()) as Job),
        ];
        for (at, job) in jobs {
            counted.queued();
            run_queued(Queued { at, job }, &counted, &clock);
        }
        let timings = counted.read();
        assert_eq!(timings.waiting, 0);
        assert_eq!(timings.waited.count, 2);
        assert_eq!(timings.waited.longest, Duration::from_millis(20), "{timings:?}");
        assert_eq!(timings.ran.longest, Duration::from_millis(30), "{timings:?}");
        assert!(
            timings.ran.at_most(500) < Duration::from_millis(1),
            "the second job's quick run counts apart from its wait: {timings:?}"
        );
    }

    #[test]
    fn a_full_lane_refuses_instead_of_growing() {
        static LANE: Lane = Lane::new("test-full", 1, 2);
        let gate = Arc::new(Barrier::new(2));
        let held = gate.clone();
        let (started, running) = channel();
        LANE.try_run(move || {
            started.send(()).unwrap();
            held.wait();
        })
        .unwrap();
        running.recv_timeout(Duration::from_secs(5)).unwrap();
        LANE.try_run(|| ()).unwrap();
        LANE.try_run(|| ()).unwrap();
        assert_eq!(LANE.try_run(|| ()), Err(Refused::Full));
        gate.wait();
    }
}
