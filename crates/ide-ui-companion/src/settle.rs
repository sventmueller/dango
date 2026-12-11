//! When a write for the iPhone follows a change: the first change after a quiet window goes out at once, those that
//! follow within the window gather into one write at its end, so a burst still costs one write per window.

use std::cell::Cell;
use std::time::{Duration, Instant};

/// The last write and whether one is due.
#[derive(Default)]
pub(crate) struct Settle {
    last: Cell<Option<Instant>>,
    pending: Cell<bool>,
}

impl Settle {
    /// A change at `now` with writes at most every `window`: `None` when a write is already due, else how long until
    /// it, zero for at once.
    pub(crate) fn changed(&self, now: Instant, window: Duration) -> Option<Duration> {
        if self.pending.replace(true) {
            return None;
        }
        Some(
            self.last
                .get()
                .map_or(Duration::ZERO, |last| (last + window).saturating_duration_since(now)),
        )
    }

    /// A write starts at `now`.
    pub(crate) fn fired(&self, now: Instant) {
        self.pending.set(false);
        self.last.set(Some(now));
    }

    /// Whether a write is due.
    pub(crate) fn pending(&self) -> bool {
        self.pending.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Duration = Duration::from_secs(1);

    #[test]
    fn a_lone_change_is_written_at_once() {
        let settle = Settle::default();
        assert_eq!(settle.changed(Instant::now(), WINDOW), Some(Duration::ZERO));
    }

    #[test]
    fn changes_before_the_write_join_it() {
        let settle = Settle::default();
        let start = Instant::now();
        assert_eq!(settle.changed(start, WINDOW), Some(Duration::ZERO));
        assert_eq!(settle.changed(start, WINDOW), None);
        assert!(settle.pending());
        settle.fired(start);
        assert!(!settle.pending());
    }

    #[test]
    fn a_change_within_the_window_waits_for_its_end() {
        let settle = Settle::default();
        let start = Instant::now();
        settle.changed(start, WINDOW);
        settle.fired(start);
        let soon = start + Duration::from_millis(300);
        assert_eq!(settle.changed(soon, WINDOW), Some(Duration::from_millis(700)));
        assert_eq!(settle.changed(soon + Duration::from_millis(100), WINDOW), None);
        settle.fired(start + WINDOW);
        assert_eq!(
            settle.changed(start + WINDOW + Duration::from_millis(10), WINDOW),
            Some(Duration::from_millis(990))
        );
    }

    #[test]
    fn a_change_after_a_quiet_window_is_written_at_once_again() {
        let settle = Settle::default();
        let start = Instant::now();
        settle.changed(start, WINDOW);
        settle.fired(start);
        assert_eq!(
            settle.changed(start + Duration::from_secs(5), WINDOW),
            Some(Duration::ZERO)
        );
    }

    #[test]
    fn a_write_without_a_change_also_counts_for_the_window() {
        let settle = Settle::default();
        let start = Instant::now();
        settle.fired(start);
        assert_eq!(
            settle.changed(start + Duration::from_millis(400), WINDOW),
            Some(Duration::from_millis(600))
        );
    }
}
