//! The rows' heights as AppKit knows them, and the corrections it still has to be told of. A height stays until its
//! correction is published, as geometry queries in between may otherwise corrupt the table's cache.

use std::collections::{BTreeMap, HashMap};

use ide_thread::EntryId;

/// The height a card turned out to have where the table has another one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Correction {
    pub(super) id: EntryId,
    width: f64,
    pub(super) before: f64,
    pub(super) after: f64,
}

pub(super) struct Heights {
    /// The width the rows were last laid out at.
    width: f64,
    /// The width and the height published for each entry, an estimate at first.
    published: HashMap<EntryId, (f64, f64)>,
    /// By row.
    corrections: BTreeMap<usize, Correction>,
}

impl Heights {
    pub(super) fn new(width: f64) -> Heights {
        Heights {
            width,
            published: HashMap::new(),
            corrections: BTreeMap::new(),
        }
    }

    /// Whether the rows are laid out at `width`, give or take what a card does not notice.
    pub(super) fn fits(&self, width: f64) -> bool {
        (width - self.width).abs() < 0.5
    }

    /// Makes `width` the one the rows are laid out at; rows out of view keep the height they have until their card is
    /// built at it.
    pub(super) fn commit(&mut self, width: f64) {
        self.width = width;
        self.corrections.clear();
    }

    /// The height published for `id`, or else what `estimate` says for the width, which counts as published from then.
    pub(super) fn known(&mut self, id: EntryId, estimate: impl FnOnce(f64) -> f64) -> f64 {
        let width = self.width;
        self.published.entry(id).or_insert_with(|| (width, estimate(width))).1
    }

    /// Notes that the card of `id` in `row` is `after` high at `width` where the table has `before`; whether the table
    /// has to be told.
    pub(super) fn record(&mut self, row: usize, id: EntryId, width: f64, before: f64, after: f64) -> bool {
        if !self.fits(width) {
            return false;
        }
        if (after - before).abs() <= 0.5 {
            self.corrections.remove(&row);
            self.published.insert(id, (width, before));
            return false;
        }
        self.corrections
            .entry(row)
            .and_modify(|correction| {
                correction.width = width;
                correction.after = after;
            })
            .or_insert(Correction {
                id,
                width,
                before,
                after,
            });
        true
    }

    /// The height the table is about to be told for `row`.
    pub(super) fn coming(&self, row: usize) -> Option<f64> {
        self.corrections.get(&row).map(|correction| correction.after)
    }

    pub(super) fn is_settled(&self) -> bool {
        self.corrections.is_empty()
    }

    /// Takes the corrections out, those whose row still shows their entry as `row_of` tells.
    pub(super) fn take_corrections(&mut self, row_of: impl Fn(EntryId) -> Option<usize>) -> Vec<(usize, Correction)> {
        std::mem::take(&mut self.corrections)
            .into_iter()
            .filter(|(row, correction)| row_of(correction.id) == Some(*row))
            .collect()
    }

    pub(super) fn publish(&mut self, correction: &Correction) {
        self.published
            .insert(correction.id, (correction.width, correction.after));
    }

    /// Moves the corrections to the rows their entries have now; without it one waiting for its flush would be lost,
    /// and its card stay squeezed into the old height.
    pub(super) fn follow_rows(&mut self, row_of: impl Fn(EntryId) -> Option<usize>) {
        self.corrections = std::mem::take(&mut self.corrections)
            .into_values()
            .filter_map(|correction| Some((row_of(correction.id)?, correction)))
            .collect();
    }

    pub(super) fn forget(&mut self, id: EntryId) {
        self.published.remove(&id);
    }

    pub(super) fn forget_corrections(&mut self) {
        self.corrections.clear();
    }

    /// Forgets every published height, as at another text size.
    pub(super) fn forget_published(&mut self) {
        self.published.clear();
    }

    pub(super) fn layout_bytes(&self) -> usize {
        self.published.capacity() * size_of::<(EntryId, (f64, f64))>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_thread::{EntryKind, Lane, Thread, ThreadId, Update, UserMessage};

    fn ids(count: usize) -> Vec<EntryId> {
        let mut thread = Thread::new(ThreadId::from("t"), "test", "/tmp");
        for _ in 0..count {
            thread.apply(Update::Put {
                lane: Lane::Main,
                key: None,
                at: std::time::UNIX_EPOCH,
                entry: EntryKind::UserMessage(UserMessage::default()),
            });
        }
        thread.entries(&Lane::Main).iter().map(|entry| entry.id).collect()
    }

    #[test]
    fn a_published_height_stays_until_its_correction_is_published() {
        let id = ids(1)[0];
        let mut heights = Heights::new(300.0);
        assert_eq!(heights.known(id, |width| width / 10.0), 30.0);
        assert!(heights.record(0, id, 300.0, 30.0, 50.0));
        assert_eq!(heights.known(id, |_| 0.0), 30.0, "the table was not told yet");
        assert_eq!(heights.coming(0), Some(50.0));
        assert!(heights.record(0, id, 300.0, 30.0, 60.0));
        let due = heights.take_corrections(|_| Some(0));
        assert_eq!((due[0].1.before, due[0].1.after), (30.0, 60.0), "the latest one counts");
        heights.publish(&due[0].1);
        assert_eq!(heights.known(id, |_| 0.0), 60.0);
        assert!(heights.is_settled());
    }

    #[test]
    fn a_card_that_fits_again_withdraws_its_correction() {
        let id = ids(1)[0];
        let mut heights = Heights::new(300.0);
        assert!(heights.record(0, id, 300.0, 30.0, 50.0));
        assert!(!heights.record(0, id, 300.0, 30.0, 30.4));
        assert!(heights.is_settled());
        assert_eq!(heights.known(id, |_| 0.0), 30.0);
    }

    #[test]
    fn a_measurement_at_another_width_does_not_count() {
        let id = ids(1)[0];
        let mut heights = Heights::new(300.0);
        assert!(!heights.record(0, id, 320.0, 30.0, 50.0));
        assert!(heights.record(0, id, 300.0, 30.0, 50.0));
        heights.commit(320.0);
        assert!(heights.is_settled(), "what was measured at the old width goes");
        assert!(heights.fits(320.4) && !heights.fits(300.0));
    }

    #[test]
    fn corrections_follow_their_entries_to_other_rows() {
        let ids = ids(2);
        let mut heights = Heights::new(300.0);
        heights.record(0, ids[0], 300.0, 30.0, 50.0);
        heights.record(1, ids[1], 300.0, 30.0, 70.0);
        heights.follow_rows(|id| (id == ids[1]).then_some(4));
        assert_eq!(heights.coming(4), Some(70.0));
        assert_eq!(heights.coming(0), None, "its entry has no row any more");
        assert!(
            heights.take_corrections(|_| Some(5)).is_empty(),
            "the row shows another entry"
        );
    }
}
