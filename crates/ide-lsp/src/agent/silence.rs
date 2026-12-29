//! When the servers are done with a text. A server does not say so, so its silence does.

use std::time::{Duration, Instant};

/// How long the servers must be silent after they published for the present text.
const QUIET: Duration = Duration::from_secs(1);

/// How long they must be silent before a text they published nothing for counts as checked, as some publish nothing
/// where nothing changed.
const SILENT: Duration = Duration::from_secs(3);

/// The longest wait for the problems of one file, once its server is ready.
const LIMIT: Duration = Duration::from_secs(30);

/// When the servers count as done with a text.
pub struct Silence {
    /// The number the first list for the text has at least.
    from: u64,
    /// The number of the latest list at the last look.
    newest: Option<u64>,
    /// When they last were at work.
    last: Instant,
    until: Instant,
}

/// What a look at the servers' silence finds.
#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    Checked,
    /// The time is up and nothing was published for the present text.
    Late,
}

impl Silence {
    /// The wait that begins at `now` for a list numbered `from` or later, with the latest one numbered `newest`.
    pub fn new(from: u64, newest: Option<u64>, now: Instant) -> Silence {
        Silence {
            from,
            newest,
            last: now,
            until: now + LIMIT,
        }
    }

    /// Whether the list numbered `newest` is for the present text.
    pub fn is_new(&self, newest: Option<u64>) -> bool {
        newest.is_some_and(|number| number >= self.from)
    }

    /// What came of the wait at `now`, with the latest list numbered `newest` and the servers `busy` or not; `None`
    /// while it goes on.
    pub fn over(&mut self, newest: Option<u64>, busy: bool, now: Instant) -> Option<Found> {
        if busy || newest != self.newest {
            self.newest = newest;
            self.last = now;
        }
        let fresh = self.is_new(newest);
        let enough = if fresh { QUIET } else { SILENT };
        if !busy && now.saturating_duration_since(self.last) >= enough {
            return Some(Found::Checked);
        }
        (now >= self.until).then_some(if fresh { Found::Checked } else { Found::Late })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_text_is_checked_after_its_first_list_and_a_quiet_time() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let mut wait = Silence::new(5, Some(3), start);
        assert_eq!(
            wait.over(Some(3), false, after(1500)),
            None,
            "the list is of the old text"
        );
        assert_eq!(wait.over(Some(5), false, after(2000)), None);
        assert_eq!(wait.over(Some(6), false, after(2800)), None, "another list came");
        assert_eq!(wait.over(Some(6), true, after(3700)), None, "it checks on");
        assert_eq!(wait.over(Some(6), false, after(4600)), None);
        assert_eq!(wait.over(Some(6), false, after(4700)), Some(Found::Checked));
    }

    #[test]
    fn a_server_that_says_nothing_counts_after_a_longer_silence_and_one_at_work_only_to_the_limit() {
        let start = Instant::now();
        let mut silent = Silence::new(5, None, start);
        assert_eq!(silent.over(None, false, start + QUIET), None);
        assert_eq!(silent.over(None, false, start + SILENT), Some(Found::Checked));
        let mut unchanged = Silence::new(0, Some(2), start);
        assert_eq!(unchanged.over(Some(2), false, start + QUIET), Some(Found::Checked));
        let mut busy = Silence::new(5, Some(2), start);
        assert_eq!(busy.over(Some(2), true, start + LIMIT / 2), None);
        assert_eq!(busy.over(Some(2), true, start + LIMIT), Some(Found::Late));
        assert_eq!(busy.over(Some(7), true, start + LIMIT), Some(Found::Checked));
    }
}
