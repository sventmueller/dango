//! When the open thread is read again on its own: every second while it may change, ever further apart while it rests
//! (E411).

use std::time::{Duration, Instant};

/// How long to wait before reading the thread again while it may change.
const POLL: Duration = Duration::from_secs(1);
/// The longest pause between reads of a thread at rest.
const QUIET_MOST: Duration = Duration::from_secs(30);
/// How long after the thread appears it is read as if it changed: a Mac writes a thread only once it learned that this
/// iPhone shows it, which takes up to its idle poll of the presence records and a round through CloudKit.
const CATCH_UP: Duration = Duration::from_secs(20);

#[derive(Debug, Default)]
pub(crate) struct Clock {
    runs: bool,
    /// The reads in a row that found the thread at rest, which space the next further apart.
    quiet: u32,
    /// Counted up when the clock starts anew, so an older one stops.
    round: u64,
    appeared: Option<Instant>,
}

impl Clock {
    /// The thread came on screen at `now`, which starts its catching up.
    pub(crate) fn appeared(&mut self, now: Instant) {
        self.appeared = Some(now);
    }

    pub(crate) fn has_appeared(&self) -> bool {
        self.appeared.is_some()
    }

    /// The thread appeared moments ago, so the Mac may not have written it yet.
    pub(crate) fn catching_up(&self, now: Instant) -> bool {
        self.appeared
            .is_some_and(|at| now.saturating_duration_since(at) < CATCH_UP)
    }

    /// Starts the clock, or starts one that runs slow anew once the thread `may_change`; the round its ticks carry, or
    /// `None` where the clock that runs already does.
    pub(crate) fn start(&mut self, may_change: bool) -> Option<u64> {
        if self.runs && (self.quiet == 0 || !may_change) {
            return None;
        }
        self.runs = true;
        self.quiet = 0;
        self.round += 1;
        Some(self.round)
    }

    /// Whether a tick of `round` still counts.
    pub(crate) fn current(&self, round: u64) -> bool {
        self.round == round
    }

    pub(crate) fn stop(&mut self) {
        self.runs = false;
    }

    /// The pause until the next tick, which doubles with every one that finds the thread at rest.
    pub(crate) fn pause(&mut self, may_change: bool) -> Duration {
        if may_change {
            self.quiet = 0;
            return POLL;
        }
        self.quiet = self.quiet.saturating_add(1);
        POLL.saturating_mul(1 << self.quiet.min(5)).min(QUIET_MOST)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_at_rest_is_read_ever_further_apart() {
        let mut clock = Clock::default();
        let pauses: Vec<u64> = (0..7).map(|_| clock.pause(false).as_secs()).collect();
        assert_eq!(pauses, [2, 4, 8, 16, 30, 30, 30]);
        assert_eq!(clock.pause(true), POLL);
        assert_eq!(clock.pause(false).as_secs(), 2, "a change starts the row anew");
    }

    #[test]
    fn only_a_clock_that_runs_slow_starts_anew_and_the_old_one_stops() {
        let mut clock = Clock::default();
        let first = clock.start(false).expect("the first clock");
        assert_eq!(clock.start(true), None, "it runs at full speed already");
        clock.pause(false);
        assert_eq!(clock.start(false), None, "nothing to hurry for");
        let second = clock.start(true).expect("a faster clock");
        assert!(!clock.current(first) && clock.current(second));
        clock.stop();
        assert!(clock.start(false).is_some());
    }

    #[test]
    fn a_thread_catches_up_only_for_a_while_after_it_appeared() {
        let mut clock = Clock::default();
        let now = Instant::now();
        assert!(!clock.catching_up(now) && !clock.has_appeared());
        clock.appeared(now);
        assert!(clock.catching_up(now + Duration::from_secs(19)));
        assert!(!clock.catching_up(now + CATCH_UP));
        assert!(clock.has_appeared());
    }
}
