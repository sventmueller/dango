//! What keeps the parts of a terminal view from doing something too often or too late: spacing out a change that
//! costs, and telling the last of several apart from those it outdated.

use std::cell::Cell;
use std::time::{Duration, Instant};

/// When a change that was asked for happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Due {
    /// One is due already.
    Pending,
    Now,
    /// After this wait, once the caller's timer says so with [`Pace::waited`] and asks again.
    After(Duration),
}

/// Spaces out a change that costs: at once when the last one is `gap` ago, else once after the rest of the gap.
#[derive(Default)]
pub(crate) struct Pace {
    last: Cell<Option<Instant>>,
    pending: Cell<bool>,
}

impl Pace {
    /// When the change asked for at `now` happens; `Now` notes it as the last.
    pub(crate) fn ask(&self, now: Instant, gap: Duration) -> Due {
        if self.pending.get() {
            return Due::Pending;
        }
        let since = self.last.get().map_or(gap, |last| now - last);
        if since < gap {
            self.pending.set(true);
            return Due::After(gap - since);
        }
        self.last.set(Some(now));
        Due::Now
    }

    /// The wait `After` asked for is over.
    pub(crate) fn waited(&self) {
        self.pending.set(false);
    }
}

/// Numbers things of which only the last counts, such as notices and searches.
#[derive(Default)]
pub(crate) struct Latest(Cell<u64>);

impl Latest {
    /// The number of a new one, which outdates those before.
    pub(crate) fn next(&self) -> u64 {
        self.0.set(self.0.get() + 1);
        self.0.get()
    }

    pub(crate) fn is(&self, number: u64) -> bool {
        self.0.get() == number
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_happens_at_once_and_then_at_most_every_gap() {
        let pace = Pace::default();
        let now = Instant::now();
        let ms = Duration::from_millis;
        assert_eq!(pace.ask(now, ms(250)), Due::Now);
        assert_eq!(pace.ask(now + ms(50), ms(250)), Due::After(ms(200)));
        assert_eq!(pace.ask(now + ms(100), ms(250)), Due::Pending);
        pace.waited();
        assert_eq!(pace.ask(now + ms(250), ms(250)), Due::Now);
    }

    #[test]
    fn only_the_last_number_counts() {
        let latest = Latest::default();
        let first = latest.next();
        let second = latest.next();
        assert!(!latest.is(first));
        assert!(latest.is(second));
    }
}
