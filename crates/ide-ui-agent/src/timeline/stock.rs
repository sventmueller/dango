//! The cards a timeline built: those it keeps for scrolling back, those that take a new text in place, the running
//! times on them and the figures they wait for.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;

use ide_core::memory::held::Part as Held;
use ide_thread::{Entry, EntryId};
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use splat_render::js::Key;

use super::inline::{self, Grown};
use super::kept::Kept;
use crate::cards::noted::Parts;
use crate::cards::{Live, Part};
use crate::figures::Figures;
use crate::row::TimelineRow;
use ide_ui_common::util::ns;

pub(super) struct Stock {
    kept: Kept<Retained<TimelineRow>, Retained<NSView>>,
    /// The cards of thoughts and tool calls, which take a new text in place.
    inline: inline::Cards,
    live: RefCell<Vec<Live>>,
    /// The figures the answers of every tab share, which a card records those it uses in.
    figures: Rc<Figures>,
    /// The figures each entry's card waits for.
    awaited: RefCell<HashMap<EntryId, Vec<Key>>>,
    built: Cell<usize>,
}

/// A card just built, measured and in its cell.
pub(super) struct Fresh<'a> {
    pub(super) entry: &'a Arc<Entry>,
    pub(super) cell: &'a Retained<NSView>,
    pub(super) parts: Parts,
    pub(super) width: f64,
    pub(super) height: f64,
    /// Whether a running time shows on it.
    pub(super) runs: bool,
}

impl Stock {
    pub(super) fn new(figures: Rc<Figures>) -> Stock {
        Stock {
            kept: Kept::default(),
            inline: inline::Cards::default(),
            live: RefCell::new(Vec::new()),
            figures,
            awaited: RefCell::new(HashMap::new()),
            built: Cell::new(0),
        }
    }

    /// The row view entry `id` had before, or the one `make` makes.
    pub(super) fn row(&self, id: EntryId, make: impl FnOnce() -> Retained<TimelineRow>) -> Retained<TimelineRow> {
        self.kept.row(id, make, in_view)
    }

    /// The cell kept for `entry` at `width` and its height.
    pub(super) fn get(&self, entry: &Arc<Entry>, width: f64) -> Option<(Retained<NSView>, f64)> {
        self.kept.get(entry, width)
    }

    /// Where the cards list the labels of their running times.
    pub(super) fn live(&self) -> &RefCell<Vec<Live>> {
        &self.live
    }

    /// Notes the figures `build` uses as those the card of `id` waits for.
    pub(super) fn with_figures<R>(&self, id: EntryId, build: impl FnOnce() -> R) -> R {
        let (built, figures) = crate::figures::collect(&self.figures, build);
        self.awaited.borrow_mut().insert(id, figures);
        built
    }

    /// Has `update` change the text of the card of `id`, whose figures change only where it says it did.
    pub(super) fn update_figures(&self, id: EntryId, update: impl FnOnce() -> bool) -> bool {
        let (updated, figures) = crate::figures::collect(&self.figures, update);
        if updated {
            self.awaited.borrow_mut().insert(id, figures);
        }
        updated
    }

    pub(super) fn count_built(&self) {
        self.built.set(self.built.get() + 1);
    }

    #[cfg(feature = "selftest")]
    pub(super) fn built(&self) -> usize {
        self.built.get()
    }

    pub(super) fn add(&self, card: Fresh<'_>) {
        self.inline.built(card.entry, card.cell, card.parts);
        // A running time only advances while its label is listed in `live`, which a card scrolled away leaves.
        if !card.runs {
            self.kept.put(card.entry, card.width, card.height, card.cell, in_view);
        }
    }

    /// Shows the new state of `entry` in `cell`, where only the text of its card changed; `open` tells the parts the
    /// user opened.
    pub(super) fn update_in_place(&self, entry: &Arc<Entry>, cell: &NSView, open: impl Fn(Part) -> bool) -> Grown {
        self.inline
            .update(entry, cell, open, |id, update| self.update_figures(id, update))
    }

    /// The kept card of `entry` took its new state in place and is `height` high now.
    pub(super) fn renew(&self, entry: &Arc<Entry>, height: f64) {
        self.kept.renew(entry, height);
    }

    /// The entries whose cards wait for one of `keys`.
    pub(super) fn waiting_for(&self, keys: &[Key]) -> Vec<EntryId> {
        (self.awaited.borrow().iter())
            .filter(|(_, wanted)| wanted.iter().any(|key| keys.contains(key)))
            .map(|(id, _)| *id)
            .collect()
    }

    /// Advances the running times of the cards in view; whether any runs.
    pub(super) fn tick(&self, now: SystemTime) -> bool {
        let mut live = self.live.borrow_mut();
        live.retain(|l| l.label.window().is_some());
        for l in live.iter() {
            l.label.setStringValue(&ns(&crate::format::elapsed(
                now.duration_since(l.since).unwrap_or_default(),
            )));
        }
        !live.is_empty()
    }

    /// Lets go of the card of `id`, which has to be built again.
    pub(super) fn forget(&self, id: EntryId) {
        self.kept.forget(id);
    }

    /// The entry `id` lost its row.
    pub(super) fn remove(&self, id: EntryId) {
        self.kept.remove(id);
        self.awaited.borrow_mut().remove(&id);
    }

    /// Every card has to be built again.
    pub(super) fn forget_all(&self) {
        self.kept.clear();
    }

    /// Lets go of the cards, as the table lets go of its rows.
    pub(super) fn let_go(&self) {
        self.live.borrow_mut().clear();
        self.kept.clear();
        self.inline.clear();
    }

    /// Lets go of everything, as nothing shows the cards again.
    pub(super) fn close(&self) {
        self.let_go();
        self.awaited.borrow_mut().clear();
    }

    /// The entries the cards were built from, for the app's account.
    pub(super) fn held(&self, parts: &mut Vec<Held>) {
        self.inline.held(parts);
    }

    /// How many cards hold a version of their entry other than `current`'s.
    #[cfg(feature = "selftest")]
    pub(super) fn stale(&self, current: impl Fn(EntryId) -> Option<Arc<Entry>>) -> usize {
        self.inline.stale(current)
    }
}

/// Whether a kept row view or cell is in the table's view.
fn in_view(row: Option<&Retained<TimelineRow>>, cell: Option<&Retained<NSView>>) -> bool {
    row.is_some_and(|row| row.window().is_some()) || cell.is_some_and(|cell| cell.window().is_some())
}
