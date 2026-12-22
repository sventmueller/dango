//! How long a lane's jobs waited for a thread and how long they ran, counted apart with a few atomic adds per job.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

/// How many powers of two of a microsecond a spread tells apart; the last bucket takes everything from about 8 s on.
pub const BUCKETS: usize = 24;

/// What a lane did since its first job.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Timings {
    /// From queueing a job until a thread took it.
    pub waited: Spread,
    /// From a thread taking a job until it ended, a panic included.
    pub ran: Spread,
    /// The jobs queued now that no thread took yet.
    pub waiting: usize,
}

/// A histogram of durations: bucket `n` counts those under 2ⁿ µs that no lower bucket took.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Spread {
    pub count: u64,
    pub total: Duration,
    pub longest: Duration,
    pub buckets: [u64; BUCKETS],
}

impl Spread {
    /// The bound below which at least `per_mille` of the durations lie, such as 950 for the p95; rounded up to the
    /// bucket's edge and never above `longest`.
    pub fn at_most(&self, per_mille: u64) -> Duration {
        if self.count == 0 {
            return Duration::ZERO;
        }
        let wanted = self.count.saturating_mul(per_mille.min(1000)).div_ceil(1000).max(1);
        let mut seen = 0;
        for (n, count) in self.buckets.iter().enumerate() {
            seen += count;
            if seen >= wanted {
                return edge(n).min(self.longest);
            }
        }
        self.longest
    }
}

fn edge(bucket: usize) -> Duration {
    if bucket + 1 >= BUCKETS {
        Duration::MAX
    } else {
        Duration::from_micros(1 << bucket)
    }
}

/// The counters a lane's threads add to.
#[derive(Default)]
pub(super) struct Clock {
    waited: Tally,
    ran: Tally,
    waiting: AtomicUsize,
}

impl Clock {
    pub(super) fn queued(&self) {
        self.waiting.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn taken_back(&self) {
        self.waiting.fetch_sub(1, Ordering::Relaxed);
    }

    pub(super) fn taken(&self, waited: Duration) {
        self.waiting.fetch_sub(1, Ordering::Relaxed);
        self.waited.add(waited);
    }

    pub(super) fn ran(&self, ran: Duration) {
        self.ran.add(ran);
    }

    pub(super) fn read(&self) -> Timings {
        Timings {
            waited: self.waited.read(),
            ran: self.ran.read(),
            waiting: self.waiting.load(Ordering::Relaxed),
        }
    }
}

struct Tally {
    count: AtomicU64,
    total_ns: AtomicU64,
    longest_ns: AtomicU64,
    buckets: [AtomicU64; BUCKETS],
}

impl Default for Tally {
    fn default() -> Tally {
        Tally {
            count: AtomicU64::new(0),
            total_ns: AtomicU64::new(0),
            longest_ns: AtomicU64::new(0),
            buckets: std::array::from_fn(|_| AtomicU64::new(0)),
        }
    }
}

impl Tally {
    fn add(&self, took: Duration) {
        let ns = u64::try_from(took.as_nanos()).unwrap_or(u64::MAX);
        self.count.fetch_add(1, Ordering::Relaxed);
        self.total_ns.fetch_add(ns, Ordering::Relaxed);
        self.longest_ns.fetch_max(ns, Ordering::Relaxed);
        self.buckets[bucket_of(took)].fetch_add(1, Ordering::Relaxed);
    }

    fn read(&self) -> Spread {
        Spread {
            count: self.count.load(Ordering::Relaxed),
            total: Duration::from_nanos(self.total_ns.load(Ordering::Relaxed)),
            longest: Duration::from_nanos(self.longest_ns.load(Ordering::Relaxed)),
            buckets: std::array::from_fn(|n| self.buckets[n].load(Ordering::Relaxed)),
        }
    }
}

fn bucket_of(took: Duration) -> usize {
    let micros = u64::try_from(took.as_micros()).unwrap_or(u64::MAX);
    let bits = (u64::BITS - micros.leading_zeros()) as usize;
    bits.min(BUCKETS - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_fall_into_the_bucket_of_their_power_of_two() {
        assert_eq!(bucket_of(Duration::from_nanos(500)), 0);
        assert_eq!(bucket_of(Duration::from_micros(1)), 1);
        assert_eq!(bucket_of(Duration::from_micros(3)), 2);
        assert_eq!(bucket_of(Duration::from_millis(5)), 13);
        assert_eq!(bucket_of(Duration::from_secs(3600)), BUCKETS - 1);
    }

    #[test]
    fn a_share_reads_off_the_bucket_that_reaches_it() {
        let tally = Tally::default();
        for _ in 0..95 {
            tally.add(Duration::from_micros(100));
        }
        for _ in 0..5 {
            tally.add(Duration::from_millis(20));
        }
        let spread = tally.read();
        assert_eq!(spread.count, 100);
        assert_eq!(spread.longest, Duration::from_millis(20));
        assert_eq!(spread.at_most(950), Duration::from_micros(128));
        assert_eq!(spread.at_most(990), Duration::from_millis(20), "capped at the longest");
        assert_eq!(Spread::default().at_most(500), Duration::ZERO);
    }
}
