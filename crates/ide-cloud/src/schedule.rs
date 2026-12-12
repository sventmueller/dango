//! Which waiting request goes to CloudKit next: one queue per [`Priority`], a few requests in flight with slots kept
//! for [`Priority::Control`], a token bucket per priority, and after CloudKit said it is busy a wait from which the
//! priorities return one after another, [`Priority::Bulk`] last and only after waiting as long again.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::gate::{Failure, Gate};
use crate::{Counts, Priority, Stats};

/// Requests under way at once.
const IN_FLIGHT: usize = 4;
/// Requests under way at once that are not [`Priority::Control`], so the rest stays free for it.
const OTHERS_IN_FLIGHT: usize = 2;
/// How much later each priority returns than the one before it after CloudKit said it is busy.
const STAGGER: Duration = Duration::from_millis(250);
/// Floating-point slack below one token that still counts as one, so a refill never lands just short of it.
const SLACK: f64 = 1e-9;

impl Priority {
    fn index(self) -> usize {
        match self {
            Priority::Control => 0,
            Priority::State => 1,
            Priority::Watched => 2,
            Priority::Bulk => 3,
        }
    }

    /// Requests per second and how many may go at once after a quiet time.
    fn budget(self) -> (f64, f64) {
        match self {
            Priority::Control => (5.0, 5.0),
            Priority::State => (1.0, 2.0),
            Priority::Watched => (2.0, 3.0),
            Priority::Bulk => (0.5, 1.0),
        }
    }
}

#[derive(Debug)]
struct Bucket {
    tokens: f64,
    rate: f64,
    burst: f64,
    /// Until when the tokens are counted; later than now while a priority waits out a busy CloudKit.
    last: Instant,
}

impl Bucket {
    fn new(priority: Priority, now: Instant) -> Bucket {
        let (rate, burst) = priority.budget();
        Bucket {
            tokens: burst,
            rate,
            burst,
            last: now,
        }
    }

    fn refill(&mut self, now: Instant) {
        if now > self.last {
            let earned = self.rate * now.duration_since(self.last).as_secs_f64();
            self.tokens = (self.tokens + earned).min(self.burst);
            self.last = now;
        }
    }

    /// How long until a token is there, after [`Bucket::refill`] at `now`.
    fn wait(&self, now: Instant) -> Duration {
        let ahead = self.last.saturating_duration_since(now);
        let missing = 1.0 - SLACK - self.tokens;
        if missing <= 0.0 {
            return ahead;
        }
        let ms = (missing / self.rate * 1000.0).ceil();
        ahead + Duration::try_from_secs_f64(ms / 1000.0).unwrap_or(Duration::MAX)
    }

    fn take(&mut self) {
        self.tokens = (self.tokens - 1.0).max(0.0);
    }

    /// Keeps at most one token and earns none before `resume`.
    fn hold_until(&mut self, resume: Instant) {
        self.tokens = self.tokens.min(1.0);
        self.last = self.last.max(resume);
    }
}

#[derive(Debug)]
struct Lane<T> {
    queue: VecDeque<(T, Instant)>,
    bucket: Bucket,
    /// Before this nothing of the priority goes out, after CloudKit said it is busy.
    resume: Option<Instant>,
}

/// What [`Scheduler::pump`] lets go now, and how long until it may let the next one go.
#[derive(Debug)]
pub struct Pump<T> {
    /// The requests to start now, in the order they go.
    pub ready: Vec<T>,
    /// The time until a request waiting for a token or the end of a wait may go; `None` when nothing waits for time,
    /// either because the queues are empty or because the requests wait for a slot, which a completion frees.
    pub wait: Option<Duration>,
}

/// The queues of the requests of one database.
#[derive(Debug)]
pub struct Scheduler<T> {
    lanes: [Lane<T>; 4],
    gate: Gate,
    in_flight: usize,
    others: usize,
    stats: Stats,
}

impl<T> Scheduler<T> {
    /// Empty queues with full buckets as of `now`.
    pub fn new(now: Instant) -> Scheduler<T> {
        Scheduler {
            lanes: Priority::ALL.map(|priority| Lane {
                queue: VecDeque::new(),
                bucket: Bucket::new(priority, now),
                resume: None,
            }),
            gate: Gate::default(),
            in_flight: 0,
            others: 0,
            stats: Stats::default(),
        }
    }

    /// Queues `request` of `priority`, made at `now`.
    pub fn push(&mut self, priority: Priority, request: T, now: Instant) {
        self.lanes[priority.index()].queue.push_back((request, now));
    }

    /// The requests that may go at `now`, each taking a slot until [`Scheduler::finished`] frees it.
    pub fn pump(&mut self, now: Instant) -> Pump<T> {
        let mut ready = Vec::new();
        loop {
            let gate = self.gate.wait(now);
            let mut wait: Option<Duration> = None;
            let mut chosen = None;
            for priority in Priority::ALL {
                let free = self.has_slot(priority);
                let lane = &mut self.lanes[priority.index()];
                if lane.queue.is_empty() || !free {
                    continue;
                }
                lane.bucket.refill(now);
                let resume = lane
                    .resume
                    .map_or(Duration::ZERO, |at| at.saturating_duration_since(now));
                let until = gate.max(resume).max(lane.bucket.wait(now));
                if until.is_zero() {
                    chosen = Some(priority);
                    break;
                }
                wait = Some(wait.map_or(until, |shortest| shortest.min(until)));
            }
            let Some(priority) = chosen else {
                return Pump { ready, wait };
            };
            if let Some(request) = self.start(priority, now) {
                ready.push(request);
            }
        }
    }

    fn has_slot(&self, priority: Priority) -> bool {
        self.in_flight < IN_FLIGHT && (priority == Priority::Control || self.others < OTHERS_IN_FLIGHT)
    }

    fn start(&mut self, priority: Priority, now: Instant) -> Option<T> {
        let lane = &mut self.lanes[priority.index()];
        let (request, queued) = lane.queue.pop_front()?;
        lane.bucket.take();
        self.in_flight += 1;
        if priority != Priority::Control {
            self.others += 1;
        }
        let counts = self.stats.of_mut(priority);
        counts.operations += 1;
        let waited = u64::try_from(now.saturating_duration_since(queued).as_millis()).unwrap_or(u64::MAX);
        counts.waited_ms = counts.waited_ms.saturating_add(waited);
        Some(request)
    }

    /// Every queued request at once, each taking a slot, for when no timer can be had to pace them.
    pub fn release_all(&mut self, now: Instant) -> Vec<T> {
        let mut all = Vec::new();
        for priority in Priority::ALL {
            while let Some(request) = self.start(priority, now) {
                all.push(request);
            }
        }
        all
    }

    /// Frees the slot of a request of `priority` that ended at `now` with `failure`, or went through with `None`.
    pub fn finished(&mut self, priority: Priority, failure: Option<Failure>, now: Instant) {
        self.in_flight = self.in_flight.saturating_sub(1);
        if priority != Priority::Control {
            self.others = self.others.saturating_sub(1);
        }
        self.gate.ended(failure, now);
        if !matches!(failure, Some(Failure::Busy(_))) {
            return;
        }
        self.stats.of_mut(priority).busy += 1;
        let wait = self.gate.wait(now);
        let until = now + wait;
        for (step, priority) in (0u32..).zip(Priority::ALL) {
            let mut resume = until + STAGGER * step;
            if priority == Priority::Bulk {
                resume += wait;
            }
            let lane = &mut self.lanes[priority.index()];
            lane.resume = Some(lane.resume.map_or(resume, |earlier| earlier.max(resume)));
            lane.bucket.hold_until(resume);
        }
    }

    /// What the requests did so far, by priority.
    pub fn stats(&self) -> Stats {
        self.stats.clone()
    }

    /// The counts of `priority`, for what only the request's callback knows, such as the records it saved.
    pub fn counts(&mut self, priority: Priority) -> &mut Counts {
        self.stats.of_mut(priority)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pumps at `now` and returns the names that go.
    fn go(scheduler: &mut Scheduler<&'static str>, now: Instant) -> Vec<&'static str> {
        scheduler.pump(now).ready
    }

    #[test]
    fn higher_priorities_go_first_and_each_queue_keeps_its_order() {
        let now = Instant::now();
        let mut scheduler = Scheduler::new(now);
        scheduler.push(Priority::Bulk, "bulk", now);
        scheduler.push(Priority::Watched, "watched", now);
        scheduler.push(Priority::Control, "first", now);
        scheduler.push(Priority::Control, "second", now);
        assert_eq!(go(&mut scheduler, now), ["first", "second", "watched", "bulk"]);
    }

    #[test]
    fn two_slots_stay_free_for_control() {
        let now = Instant::now();
        let mut scheduler = Scheduler::new(now);
        for name in ["s1", "s2", "s3"] {
            scheduler.push(Priority::Watched, name, now);
        }
        let pump = scheduler.pump(now);
        assert_eq!(pump.ready, ["s1", "s2"]);
        assert_eq!(pump.wait, None, "the third waits for a slot, not for time");
        scheduler.push(Priority::Control, "c1", now);
        scheduler.push(Priority::Control, "c2", now);
        scheduler.push(Priority::Control, "c3", now);
        assert_eq!(go(&mut scheduler, now), ["c1", "c2"]);
        scheduler.finished(Priority::Watched, None, now);
        assert_eq!(
            go(&mut scheduler, now),
            ["c3"],
            "a freed slot goes to the higher priority"
        );
        scheduler.finished(Priority::Control, None, now);
        assert_eq!(go(&mut scheduler, now), ["s3"]);
        let stats = scheduler.stats();
        assert_eq!((stats.control.operations, stats.watched.operations), (3, 3));
    }

    #[test]
    fn buckets_pace_each_priority() {
        let now = Instant::now();
        let mut scheduler = Scheduler::new(now);
        for name in ["b1", "b2", "b3"] {
            scheduler.push(Priority::Bulk, name, now);
        }
        let pump = scheduler.pump(now);
        assert_eq!(pump.ready, ["b1"]);
        assert_eq!(pump.wait, Some(Duration::from_secs(2)));
        scheduler.finished(Priority::Bulk, None, now);
        assert!(go(&mut scheduler, now + Duration::from_millis(1999)).is_empty());
        let later = now + Duration::from_secs(2);
        assert_eq!(go(&mut scheduler, later), ["b2"]);
        assert_eq!(scheduler.stats().bulk.waited_ms, 2000);
        scheduler.finished(Priority::Bulk, None, later);
        assert_eq!(go(&mut scheduler, later + Duration::from_secs(2)), ["b3"]);
    }

    #[test]
    fn a_priority_without_a_token_lets_a_lower_one_go() {
        let now = Instant::now();
        let mut scheduler = Scheduler::new(now);
        for _ in 0..5 {
            scheduler.push(Priority::Control, "c", now);
        }
        assert_eq!(go(&mut scheduler, now).len(), 4);
        for _ in 0..4 {
            scheduler.finished(Priority::Control, None, now);
        }
        assert_eq!(go(&mut scheduler, now), ["c"]);
        scheduler.finished(Priority::Control, None, now);
        scheduler.push(Priority::Control, "control", now);
        scheduler.push(Priority::State, "state", now);
        let pump = scheduler.pump(now);
        assert_eq!(pump.ready, ["state"]);
        assert_eq!(pump.wait, Some(Duration::from_millis(200)));
    }

    #[test]
    fn after_busy_everything_waits_then_returns_staggered_by_priority() {
        let now = Instant::now();
        let mut scheduler = Scheduler::new(now);
        scheduler.push(Priority::Watched, "probe", now);
        assert_eq!(go(&mut scheduler, now), ["probe"]);
        scheduler.finished(Priority::Watched, Some(Failure::of(7, Some(3.0))), now);
        for (priority, name) in [
            (Priority::Bulk, "bulk"),
            (Priority::Watched, "watched"),
            (Priority::State, "state"),
            (Priority::Control, "control"),
        ] {
            scheduler.push(priority, name, now);
        }
        let pump = scheduler.pump(now);
        assert!(pump.ready.is_empty());
        assert_eq!(pump.wait, Some(Duration::from_secs(3)));
        let until = now + Duration::from_secs(3);
        assert!(go(&mut scheduler, until - Duration::from_millis(1)).is_empty());
        assert_eq!(go(&mut scheduler, until), ["control"]);
        assert_eq!(go(&mut scheduler, until + STAGGER), ["state"]);
        assert_eq!(go(&mut scheduler, until + STAGGER * 2), ["watched"]);
        scheduler.finished(Priority::State, None, until + STAGGER * 2);
        let pump = scheduler.pump(until + STAGGER * 3);
        assert!(pump.ready.is_empty(), "bulk waits as long again");
        assert_eq!(pump.wait, Some(Duration::from_secs(3)));
        assert_eq!(
            go(&mut scheduler, until + STAGGER * 3 + Duration::from_secs(3)),
            ["bulk"]
        );
        assert_eq!(scheduler.stats().watched.busy, 1);
    }

    #[test]
    fn the_network_gone_holds_every_priority_back_alike() {
        let now = Instant::now();
        let mut scheduler = Scheduler::new(now);
        scheduler.push(Priority::Control, "probe", now);
        assert_eq!(go(&mut scheduler, now), ["probe"]);
        scheduler.finished(Priority::Control, Some(Failure::of(3, None)), now);
        scheduler.push(Priority::Bulk, "bulk", now);
        scheduler.push(Priority::Control, "control", now);
        assert!(go(&mut scheduler, now).is_empty());
        assert_eq!(go(&mut scheduler, now + Duration::from_secs(1)), ["control", "bulk"]);
        assert_eq!(scheduler.stats().control.busy, 0);
    }

    #[test]
    fn everything_goes_at_once_without_a_timer() {
        let now = Instant::now();
        let mut scheduler = Scheduler::new(now);
        for _ in 0..6 {
            scheduler.push(Priority::Bulk, "bulk", now);
        }
        assert_eq!(scheduler.release_all(now).len(), 6);
        assert_eq!(scheduler.pump(now).wait, None);
    }
}
