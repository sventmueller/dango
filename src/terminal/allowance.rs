//! How many notifications a terminal's program may send to macOS, as Tapa allows them: a few at once, then one every
//! few seconds; the rest show only as the red dot on the terminal's tab.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How many notifications a terminal sends to macOS at once.
const BURST: u32 = 3;
/// How often a terminal sends one more once its burst is spent.
const EVERY: Duration = Duration::from_secs(5);
/// The most terminals whose allowance is kept; those with all of it back go first.
const MOST_ALLOWANCES: usize = 256;

/// What a terminal may still send: `BURST` at once, one more for each `EVERY` since.
#[derive(Debug, Clone, Copy)]
struct Allowance {
    left: u32,
    /// Since when the next one is earned.
    since: Instant,
    dropped: u32,
}

/// Whether a notification may go to macOS.
#[derive(Debug, PartialEq, Eq)]
enum Admit {
    Send,
    /// Held back; the first of a run of held back ones is reported.
    Hold {
        first: bool,
    },
}

impl Allowance {
    fn new(now: Instant) -> Allowance {
        Allowance {
            left: BURST,
            since: now,
            dropped: 0,
        }
    }

    fn earned(&self, now: Instant) -> u32 {
        let earned = now.saturating_duration_since(self.since).as_millis() / EVERY.as_millis();
        u32::try_from(earned).unwrap_or(u32::MAX)
    }

    fn take(&mut self, now: Instant) -> Admit {
        let earned = self.earned(now);
        if earned > 0 {
            self.left = self.left.saturating_add(earned).min(BURST);
            self.since = if self.left == BURST {
                now
            } else {
                self.since + EVERY * earned
            };
        }
        if self.left == 0 {
            self.dropped = self.dropped.saturating_add(1);
            return Admit::Hold {
                first: self.dropped == 1,
            };
        }
        self.left -= 1;
        self.dropped = 0;
        Admit::Send
    }
}

/// The allowance of each terminal, by view.
#[derive(Default)]
pub(crate) struct Allowances {
    by_view: RefCell<HashMap<u64, Allowance>>,
}

impl Allowances {
    /// Whether terminal `view` may send a notification to macOS at `now`, which spends one of its allowance.
    pub(super) fn admitted(&self, view: u64, now: Instant) -> bool {
        let admit = {
            let mut by_view = self.by_view.borrow_mut();
            if by_view.len() >= MOST_ALLOWANCES && !by_view.contains_key(&view) {
                by_view.retain(|_, allowance| allowance.left.saturating_add(allowance.earned(now)) < BURST);
            }
            by_view.entry(view).or_insert_with(|| Allowance::new(now)).take(now)
        };
        if admit == (Admit::Hold { first: true }) {
            crate::diag::report(
                "a terminal's notification",
                format!(
                    "terminal {view} sends more than {BURST} at once or one every {EVERY:?}; the rest show as the dot"
                ),
            );
        }
        admit == Admit::Send
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_sends_a_few_notifications_at_once_then_one_every_few_seconds() {
        let start = Instant::now();
        let allowances = Allowances::default();
        let sent = (0..100).filter(|_| allowances.admitted(1, start)).count();
        assert_eq!(sent, BURST as usize);
        assert!(allowances.admitted(2, start), "another terminal has its own");
        let mut allowance = Allowance::new(start);
        for _ in 0..BURST {
            assert_eq!(allowance.take(start), Admit::Send);
        }
        assert_eq!(allowance.take(start), Admit::Hold { first: true });
        assert_eq!(allowance.take(start + EVERY / 2), Admit::Hold { first: false });
        assert_eq!(allowance.take(start + EVERY), Admit::Send);
        assert_eq!(allowance.take(start + EVERY), Admit::Hold { first: true });
        let later = start + EVERY * 100;
        let burst = (0..10).filter(|_| allowance.take(later) == Admit::Send).count();
        assert_eq!(burst, BURST as usize, "a quiet while gives the burst back, not more");
    }

    #[test]
    fn a_full_table_forgets_the_terminals_whose_allowance_came_back() {
        let start = Instant::now();
        let allowances = Allowances::default();
        for view in 0..MOST_ALLOWANCES as u64 {
            allowances.admitted(view, start);
        }
        let later = start + EVERY * BURST;
        assert!(allowances.admitted(10_000, later));
        assert_eq!(allowances.by_view.borrow().len(), 1);
    }
}
