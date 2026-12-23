//! The diff of each order since its base as its tab shows it and offers its hunks for partial acceptance (C55, E224).
//! What was read belongs to the diff it was read for, which a key names: once the order holds another one, hunks of
//! the earlier diff never show, and an answer for it that comes late is dropped.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use ide_core::explain::Explain;
use ide_factory::{HunkId, OrderId};

use super::not_run::NotRun;
use crate::model::detail::Section;

/// How long a failed read shows before the diff is read again.
const READ_AGAIN: Duration = Duration::from_secs(10);

/// A file's diff with the id of each of its hunks.
pub(super) type ReviewFile = (ide_git::FileDiff, Vec<HunkId>);

/// The hunks of an order's diff and the diff of each of its files.
pub(super) type Read = (Vec<Section>, Vec<ReviewFile>);

/// The diffs of one folder's orders as last read, or being read.
#[derive(Default)]
pub(super) struct Diffs(BTreeMap<OrderId, Diff>);

pub(super) struct Diff {
    key: String,
    pub(super) read: Option<Read>,
    /// Why the last read failed, which shows until the next one ends.
    failure: Option<String>,
    asked: Instant,
}

/// What the tab shows of an order's diff now.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Shown {
    pub(super) sections: Vec<Section>,
    pub(super) failure: Option<String>,
    /// The diff has to be read, the first time or again.
    pub(super) read: bool,
}

impl Diffs {
    pub(super) fn of(&self, order: &OrderId, key: &str) -> Option<&Diff> {
        self.0.get(order).filter(|diff| diff.key == key)
    }

    /// What is known of the diff `key` of `order` at `now`; the caller has it read when it says so.
    pub(super) fn shown(&self, order: &OrderId, key: &str, now: Instant) -> Shown {
        let Some(diff) = self.of(order, key) else {
            return Shown {
                sections: Vec::new(),
                failure: None,
                read: true,
            };
        };
        Shown {
            sections: diff
                .read
                .as_ref()
                .map(|(sections, _)| sections.clone())
                .unwrap_or_default(),
            failure: diff.failure.clone(),
            read: diff.failure.is_some() && now.saturating_duration_since(diff.asked) > READ_AGAIN,
        }
    }

    /// The diff `key` of `order` is being read from `now` on; why its last read failed stays until then.
    pub(super) fn asked(&mut self, order: &OrderId, key: &str, now: Instant) {
        let failure = self.of(order, key).and_then(|diff| diff.failure.clone());
        let diff = Diff {
            key: key.to_string(),
            read: None,
            failure,
            asked: now,
        };
        self.0.insert(order.clone(), diff);
    }

    /// The order is gone.
    pub(super) fn forget(&mut self, order: &OrderId) {
        self.0.remove(order);
    }

    /// The read of the diff `key` of `order` ended.
    pub(super) fn came(&mut self, order: &OrderId, key: &str, read: Result<Read, NotRun>) {
        let Some(diff) = self.0.get_mut(order).filter(|diff| diff.key == key) else {
            return;
        };
        match read {
            Ok(read) => (diff.read, diff.failure) = (Some(read), None),
            Err(why) => diff.failure = Some(why.explain()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sections(name: &str) -> Vec<Section> {
        vec![Section::new(HunkId(name.into()), "a.rs", "@@ -1 +1 @@")]
    }

    fn order() -> OrderId {
        OrderId("o-1".into())
    }

    #[test]
    fn hunks_read_for_an_earlier_diff_never_show() {
        let (mut diffs, now) = (Diffs::default(), Instant::now());
        assert!(diffs.shown(&order(), "one", now).read);
        diffs.asked(&order(), "one", now);
        assert!(!diffs.shown(&order(), "one", now).read, "the read is on its way");
        diffs.came(&order(), "one", Ok((sections("h"), Vec::new())));
        assert_eq!(diffs.shown(&order(), "one", now).sections, sections("h"));

        let other = diffs.shown(&order(), "two", now);
        assert!(other.sections.is_empty() && other.read);
        diffs.asked(&order(), "two", now);
        diffs.came(&order(), "one", Ok((sections("late"), Vec::new())));
        assert!(diffs.shown(&order(), "two", now).sections.is_empty());
    }

    #[test]
    fn a_failed_read_shows_for_a_while_and_until_the_next_one_ended() {
        let (mut diffs, now) = (Diffs::default(), Instant::now());
        diffs.asked(&order(), "one", now);
        diffs.came(&order(), "one", Err(NotRun::Lost));
        let failed = |read| Shown {
            sections: Vec::new(),
            failure: Some(NotRun::Lost.explain()),
            read,
        };
        assert_eq!(diffs.shown(&order(), "one", now + READ_AGAIN), failed(false));
        let later = now + READ_AGAIN + Duration::from_secs(1);
        assert_eq!(diffs.shown(&order(), "one", later), failed(true));
        diffs.asked(&order(), "one", later);
        assert_eq!(diffs.shown(&order(), "one", later), failed(false));
        diffs.came(&order(), "one", Ok((sections("h"), Vec::new())));
        assert_eq!(diffs.shown(&order(), "one", later).failure, None);
    }
}
