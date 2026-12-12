//! How often a server without pushes looks for the iPhone's commands (E298, R131): often while the iPhone's presence
//! record is fresh, seldom otherwise, so the quota of phase 21 lasts.

use std::time::Duration;

/// The polling intervals of a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cadence {
    /// The interval while the iPhone was in front lately.
    pub often: Duration,
    /// The interval otherwise.
    pub seldom: Duration,
    /// How long after the presence record's last time the iPhone counts as in front.
    pub fresh_for: Duration,
}

impl Cadence {
    /// Every 2 s while the presence record is younger than `fresh_for`, else every 60 s.
    pub fn new(fresh_for: Duration) -> Cadence {
        Cadence {
            often: Duration::from_secs(2),
            seldom: Duration::from_secs(60),
            fresh_for,
        }
    }

    /// Whether the presence record written at `seen` counts as fresh at `now`, both in milliseconds since 1970; a time
    /// ahead of `now` counts as written now.
    pub fn is_fresh(&self, seen: Option<f64>, now: f64) -> bool {
        let fresh_ms = self.fresh_for.as_secs_f64() * 1000.0;
        seen.is_some_and(|seen| (now - seen).max(0.0) < fresh_ms)
    }

    /// How long to wait before the next poll, given the presence record's time `seen` at `now`.
    pub fn next(&self, seen: Option<f64>, now: f64) -> Duration {
        if self.is_fresh(seen, now) {
            self.often
        } else {
            self.seldom
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTES_2: Duration = Duration::from_secs(120);

    #[test]
    fn a_fresh_presence_polls_every_two_seconds_and_a_stale_one_every_minute() {
        let cadence = Cadence::new(MINUTES_2);
        let now = 1_000_000_000.0;
        assert_eq!(cadence.next(Some(now - 1_000.0), now), Duration::from_secs(2));
        assert_eq!(cadence.next(Some(now - 119_999.0), now), Duration::from_secs(2));
        assert_eq!(cadence.next(Some(now - 120_000.0), now), Duration::from_secs(60));
        assert_eq!(cadence.next(None, now), Duration::from_secs(60));
    }

    #[test]
    fn a_presence_from_a_clock_ahead_counts_as_fresh() {
        let cadence = Cadence::new(MINUTES_2);
        assert!(cadence.is_fresh(Some(2_000.0), 1_000.0));
    }
}
