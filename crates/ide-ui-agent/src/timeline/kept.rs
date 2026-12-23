//! The row views and cards of rows scrolled away, kept so scrolling back hands the table the same row view with the
//! same cell in it instead of building the card again; a kept card counts only for the entry it was built from, at
//! the width it was built for, while an entry's row view serves whatever card it shows. A card holds its entry only
//! weakly, so a version of an entry the thread replaced does not stay in memory beside the new one for its card (E327).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::{Arc, Weak};

use ide_thread::{Entry, EntryId};

/// How many entries a timeline keeps a row view or card for beyond those in view and those built ahead of them.
const KEPT: usize = 40;
/// The cards built ahead of the screen, which are not in view yet: as many rows below and above it.
const AHEAD: usize = 2 * super::ahead::AHEAD;

struct Card<C> {
    /// A weak reference keeps the allocation, so the pointer the card is matched by cannot be reused by another entry.
    entry: Weak<Entry>,
    width: f64,
    height: f64,
    cell: C,
}

struct Slot<R, C> {
    row: Option<R>,
    card: Option<Card<C>>,
    used: u64,
}

/// The row views of type `R` and cards in cells of type `C`, by entry.
pub(super) struct Kept<R, C> {
    slots: RefCell<HashMap<EntryId, Slot<R, C>>>,
    clock: Cell<u64>,
}

impl<R, C> Default for Kept<R, C> {
    fn default() -> Self {
        Kept {
            slots: RefCell::new(HashMap::new()),
            clock: Cell::new(0),
        }
    }
}

impl<R: Clone, C: Clone> Kept<R, C> {
    /// The row view of entry `id`, made by `make` the first time; `shown` tells a row view or cell in view.
    pub(super) fn row(
        &self,
        id: EntryId,
        make: impl FnOnce() -> R,
        shown: impl Fn(Option<&R>, Option<&C>) -> bool,
    ) -> R {
        let used = self.tick();
        let mut slots = self.slots.borrow_mut();
        let slot = slots.entry(id).or_insert_with(|| Slot {
            row: None,
            card: None,
            used,
        });
        slot.used = used;
        let row = slot.row.get_or_insert_with(make).clone();
        trim(&mut slots, shown);
        row
    }

    /// The cell built for `entry` at `width` and its measured height, if it is kept.
    pub(super) fn get(&self, entry: &Arc<Entry>, width: f64) -> Option<(C, f64)> {
        let used = self.tick();
        let mut slots = self.slots.borrow_mut();
        let slot = slots.get_mut(&entry.id)?;
        let card = slot.card.as_ref()?;
        if !std::ptr::eq(card.entry.as_ptr(), Arc::as_ptr(entry)) || (card.width - width).abs() >= 0.5 {
            return None;
        }
        slot.used = used;
        Some((card.cell.clone(), card.height))
    }

    /// Keeps `cell`, built for `entry` at `width`, `height` high; beyond the bound lets go of the row views and cards
    /// used longest ago that are not `shown`.
    pub(super) fn put(
        &self,
        entry: &Arc<Entry>,
        width: f64,
        height: f64,
        cell: &C,
        shown: impl Fn(Option<&R>, Option<&C>) -> bool,
    ) {
        let used = self.tick();
        let mut slots = self.slots.borrow_mut();
        let slot = slots.entry(entry.id).or_insert_with(|| Slot {
            row: None,
            card: None,
            used,
        });
        slot.used = used;
        slot.card = Some(Card {
            entry: Arc::downgrade(entry),
            width,
            height,
            cell: cell.clone(),
        });
        trim(&mut slots, shown);
    }

    /// The kept card of `entry`'s id took the state of `entry` in place and is `height` high now.
    pub(super) fn renew(&self, entry: &Arc<Entry>, height: f64) {
        if let Some(card) = self
            .slots
            .borrow_mut()
            .get_mut(&entry.id)
            .and_then(|slot| slot.card.as_mut())
        {
            card.entry = Arc::downgrade(entry);
            card.height = height;
        }
    }

    /// Lets go of the card of `id`, which has to be built again; its row view stays.
    pub(super) fn forget(&self, id: EntryId) {
        if let Some(slot) = self.slots.borrow_mut().get_mut(&id) {
            slot.card = None;
        }
    }

    /// Lets go of the row view and card of `id`, whose entry no longer has a row.
    pub(super) fn remove(&self, id: EntryId) {
        self.slots.borrow_mut().remove(&id);
    }

    /// Lets go of every row view and card.
    pub(super) fn clear(&self) {
        self.slots.borrow_mut().clear();
    }

    fn tick(&self) -> u64 {
        let now = self.clock.get() + 1;
        self.clock.set(now);
        now
    }
}

/// Lets go of the slots used longest ago that are not `shown` once there are more than [`KEPT`] or than those shown
/// and built ahead; a quarter below that, so it does not sort them at every card.
fn trim<R, C>(slots: &mut HashMap<EntryId, Slot<R, C>>, shown: impl Fn(Option<&R>, Option<&C>) -> bool) {
    if slots.len() <= KEPT {
        return;
    }
    let mut away: Vec<(u64, EntryId)> = slots
        .iter()
        .filter(|(_, slot)| !shown(slot.row.as_ref(), slot.card.as_ref().map(|card| &card.cell)))
        .map(|(id, slot)| (slot.used, *id))
        .collect();
    let in_view = slots.len() - away.len();
    if slots.len() <= KEPT.max(in_view + AHEAD) {
        return;
    }
    away.sort_unstable_by_key(|(used, _)| *used);
    let over = slots.len() - (KEPT * 3 / 4).max(in_view + AHEAD);
    for (_, id) in away.into_iter().take(over) {
        slots.remove(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_thread::{EntryKind, Lane, Thread, ThreadId, Update, UserMessage};

    fn entries(count: usize) -> Vec<Arc<Entry>> {
        let mut thread = Thread::new(ThreadId::from("t"), "test", "/tmp");
        for _ in 0..count {
            thread.apply(Update::Put {
                lane: Lane::Main,
                key: None,
                at: std::time::UNIX_EPOCH,
                entry: EntryKind::UserMessage(UserMessage::default()),
            });
        }
        thread.entries(&Lane::Main).to_vec()
    }

    fn never(_: Option<&usize>, _: Option<&usize>) -> bool {
        false
    }

    #[test]
    fn a_card_is_kept_for_its_entry_at_its_width_only() {
        let kept: Kept<usize, usize> = Kept::default();
        let entry = entries(1).remove(0);
        kept.put(&entry, 300.0, 40.0, &7, never);
        assert_eq!(kept.get(&entry, 300.2), Some((7, 40.0)));
        assert_eq!(kept.get(&entry, 320.0), None, "another width");
        let changed = Arc::new((*entry).clone());
        assert_eq!(kept.get(&changed, 300.0), None, "the entry changed");
        kept.renew(&changed, 44.0);
        assert_eq!(
            kept.get(&changed, 300.0),
            Some((7, 44.0)),
            "the card took the change in place"
        );
        kept.forget(entry.id);
        assert_eq!(kept.get(&entry, 300.0), None);
    }

    #[test]
    fn a_kept_card_lets_go_of_a_version_of_its_entry_the_thread_replaced() {
        let kept: Kept<usize, usize> = Kept::default();
        let entry = entries(1).remove(0);
        kept.put(&entry, 300.0, 40.0, &7, never);
        assert_eq!(Arc::strong_count(&entry), 1, "the card holds no second copy");
        let weak = Arc::downgrade(&entry);
        let changed = Arc::new((*entry).clone());
        drop(entry);
        assert!(
            weak.upgrade().is_none(),
            "the replaced version is gone though its card is kept"
        );
        assert_eq!(
            kept.get(&changed, 300.0),
            None,
            "and the card does not count for the new one"
        );
        kept.renew(&changed, 44.0);
        assert_eq!(kept.get(&changed, 300.0), Some((7, 44.0)));
        assert_eq!(Arc::strong_count(&changed), 1);
    }

    #[test]
    fn an_entry_gets_back_the_row_view_it_had_whatever_its_card() {
        let kept: Kept<usize, usize> = Kept::default();
        let entry = entries(1).remove(0);
        let made = Cell::new(0);
        let make = || {
            made.set(made.get() + 1);
            made.get()
        };
        let first = kept.row(entry.id, make, never);
        kept.put(&entry, 300.0, 40.0, &7, never);
        kept.forget(entry.id);
        assert_eq!(
            kept.row(entry.id, make, never),
            first,
            "a card built again goes into the same row view"
        );
        assert_eq!(made.get(), 1);
        kept.remove(entry.id);
        assert_ne!(
            kept.row(entry.id, make, never),
            first,
            "a removed entry's row view went with it"
        );
    }

    #[test]
    fn beyond_its_bound_the_cards_used_longest_ago_go_but_not_those_shown() {
        let kept: Kept<usize, usize> = Kept::default();
        let all = entries(KEPT + 1);
        for (n, entry) in all.iter().enumerate() {
            kept.put(entry, 300.0, 40.0, &n, |_, cell| cell.is_some_and(|n| *n < 10));
        }
        assert!(kept.slots.borrow().len() <= KEPT * 3 / 4);
        for (n, entry) in all.iter().enumerate().take(10) {
            assert_eq!(kept.get(entry, 300.0), Some((n, 40.0)), "shown card {n}");
        }
        assert_eq!(kept.get(&all[KEPT], 300.0), Some((KEPT, 40.0)), "the newest");
        assert_eq!(kept.get(&all[10], 300.0), None, "the oldest away");
    }

    #[test]
    fn a_tall_screen_keeps_its_rows_and_those_built_ahead() {
        let kept: Kept<usize, usize> = Kept::default();
        let shown = KEPT;
        let all = entries(shown + AHEAD);
        for (n, entry) in all.iter().enumerate() {
            kept.put(entry, 300.0, 40.0, &n, |_, cell| cell.is_some_and(|n| *n < shown));
        }
        for entry in &all {
            assert!(
                kept.get(entry, 300.0).is_some(),
                "every row in view and every one built ahead"
            );
        }
    }
}
