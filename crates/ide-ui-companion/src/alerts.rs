//! How many notifications a Mac sends (E275): up to [`MOST`] a minute one by one, beyond that one that says how many
//! more wait, at most once a minute, so a crowd of agents waiting at once costs a bounded number of pushes.

use std::collections::VecDeque;

/// The notifications a minute that go one by one.
pub(crate) const MOST: usize = 6;
const MINUTE_MS: f64 = 60_000.0;

/// When the last notifications went.
#[derive(Debug, Default)]
pub(crate) struct Alerts {
    sent: VecDeque<f64>,
    summary: Option<f64>,
}

impl Alerts {
    /// Whether a notification may go one by one at `now`, which then counts.
    pub(crate) fn allow(&mut self, now: f64) -> bool {
        while self.sent.front().is_some_and(|at| now - at >= MINUTE_MS) {
            self.sent.pop_front();
        }
        if self.sent.len() >= MOST {
            return false;
        }
        self.sent.push_back(now);
        true
    }

    /// Whether a notification of how many more wait may go at `now`, which then counts.
    pub(crate) fn allow_summary(&mut self, now: f64) -> bool {
        if self.summary.is_some_and(|at| now - at < MINUTE_MS) {
            return false;
        }
        self.summary = Some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_a_minute_go_one_by_one_and_one_summary_a_minute() {
        let mut alerts = Alerts::default();
        assert!((0..MOST).all(|n| alerts.allow(f64::from(u32::try_from(n).unwrap_or(0)))));
        assert!(!alerts.allow(10.0));
        assert!(alerts.allow_summary(10.0));
        assert!(!alerts.allow_summary(30_000.0));
        assert!(alerts.allow(MINUTE_MS));
        assert!(alerts.allow_summary(MINUTE_MS + 10.0));
    }
}
