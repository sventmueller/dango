//! Where the reads of each folder's issues stand (E176): one at a time, none before a rate limit is over, and a failure that
//! lasts told once.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use ide_factory::OrderId;

use super::releases::Judged;

/// Where intake stands for each folder, while the app runs.
#[derive(Default)]
pub(super) struct Intake {
    pub(super) ticking: bool,
    pub(super) folders: BTreeMap<PathBuf, FolderIntake>,
}

#[derive(Default)]
pub(super) struct FolderIntake {
    pub(super) reading: bool,
    /// No read before this time, in seconds since 1970, after a rate limit.
    pub(super) not_before: i64,
    /// The last failure reported, so one that lasts is reported once.
    pub(super) failure: Option<String>,
    /// The orders whose issue is being read again.
    pub(super) checking: BTreeSet<OrderId>,
    /// The issues whose orders are on their way, which the record of taken ones on disk may not name yet.
    pub(super) claimed: BTreeMap<OrderId, String>,
    pub(super) refused: BTreeMap<OrderId, String>,
    pub(super) judged: Judged,
}

/// How long the reads are held back by a rate limit that does not say until when, in seconds.
const HELD: i64 = 15 * 60;

impl FolderIntake {
    /// Whether the folder's issues may be read at `now`; if so, their read counts as on its way.
    pub(super) fn begin(&mut self, now: i64) -> bool {
        let may = !self.reading && now >= self.not_before;
        self.reading |= may;
        may
    }

    /// Whether a rate limit holds the folder's reads back at `now`.
    pub(super) fn held(&self, now: i64) -> bool {
        now < self.not_before
    }

    /// Whether the issue of `order` may be read again at `now`; if so, its read counts as on its way.
    pub(super) fn begin_check(&mut self, order: &OrderId, now: i64) -> bool {
        now >= self.not_before && self.checking.insert(order.clone())
    }

    /// The read of the folder's issues ended with `error`; what to report of it, once for a failure that lasts. A rate
    /// limit is none, it only holds the reads back.
    pub(super) fn ended(&mut self, error: Option<&ide_ci::Error>, now: i64) -> Option<String> {
        self.reading = false;
        let limited = self.hold_back(error, now);
        self.failed(error.filter(|_| !limited).map(ToString::to_string))
    }

    /// The read ended without its issues for `why`; it, if it is news.
    pub(super) fn unread(&mut self, why: String) -> Option<String> {
        self.reading = false;
        self.failed(Some(why))
    }

    pub(super) fn failed(&mut self, failure: Option<String>) -> Option<String> {
        let news = failure != self.failure;
        self.failure.clone_from(&failure);
        failure.filter(|_| news)
    }

    /// Holds the reads back if `error` is a rate limit; whether it is one.
    pub(super) fn hold_back(&mut self, error: Option<&ide_ci::Error>, now: i64) -> bool {
        let Some(ide_ci::Error::RateLimited { until }) = error else {
            return false;
        };
        self.not_before = until.unwrap_or(now + HELD);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_reads_its_issues_once_at_a_time_and_not_before_a_rate_limit_is_over() {
        let mut state = FolderIntake::default();
        assert!(state.begin(100));
        assert!(!state.begin(100), "a read is on its way");
        assert_eq!(
            state.ended(Some(&ide_ci::Error::RateLimited { until: Some(200) }), 100),
            None
        );
        assert!(!state.begin(199) && !state.begin_check(&OrderId("o-1".into()), 199));
        assert!(state.begin(200));
        state.ended(Some(&ide_ci::Error::RateLimited { until: None }), 200);
        assert!(!state.begin(200 + HELD - 1) && state.begin(200 + HELD));
    }

    #[test]
    fn a_failure_that_lasts_is_reported_once() {
        let mut state = FolderIntake::default();
        assert_eq!(state.unread("no".into()).as_deref(), Some("no"));
        assert_eq!(state.unread("no".into()), None);
        assert_eq!(state.ended(None, 0), None);
        assert_eq!(state.unread("no".into()).as_deref(), Some("no"));
    }

    #[test]
    fn an_order_whose_issue_is_being_read_is_not_asked_for_again() {
        let mut state = FolderIntake::default();
        let order = OrderId("o-1".into());
        assert!(state.begin_check(&order, 0) && !state.begin_check(&order, 0));
    }
}
