//! A timeline out of view for a while lets go of the cards it built; their heights stay, so coming back builds only
//! the cards in view, at the place it showed. A window covered by others or on another Space is out of view too.

use std::rc::Rc;
use std::time::Duration;

use ide_core::memory::held::{Kind, Part, json_bytes};

use super::Timeline;
use crate::tab::AgentTab;

/// How long a timeline stays out of view before it lets go of its cards.
const PARK_AFTER: Duration = Duration::from_secs(30);

impl Timeline {
    /// Lets the timeline of `tab` let go of its cards once it stayed out of view, and build them again when it shows,
    /// which also starts a restored session that waited for it.
    pub(crate) fn watch(tab: &Rc<AgentTab>) {
        let (came, away) = (Rc::downgrade(tab), Rc::downgrade(tab));
        crate::in_view::watch_view(
            tab.conversation().view(),
            move || {
                if let Some(tab) = came.upgrade() {
                    tab.conversation().unpark();
                    tab.parking.wake_deferred(&tab);
                    tab.attention.start_ticking(&tab);
                }
            },
            Some((
                PARK_AFTER,
                Box::new(move || {
                    if let Some(tab) = away.upgrade() {
                        tab.conversation().park();
                    }
                }),
            )),
        );
    }

    /// The rows the table shows: none while parked.
    pub(crate) fn table_rows(&self) -> usize {
        if self.backlog.is_parked() { 0 } else { self.count() }
    }

    /// Whether the timeline let go of its cards.
    pub(crate) fn is_parked(&self) -> bool {
        self.backlog.is_parked()
    }

    /// Whether some of the timeline shows on a screen, for the app's watch of tabs out of view.
    pub(crate) fn seen(&self) -> bool {
        self.is_seen()
    }

    /// Lets go of the cards now, as staying out of view does, under memory pressure; a timeline in view keeps them.
    pub(crate) fn relieve(&self) {
        self.park();
    }

    /// The entries, counted once however many timelines, cards and bridges share them, a version the thread replaced
    /// that a card still holds apart; and the layout kept for the rows.
    pub(crate) fn held(&self, parts: &mut Vec<Part>) {
        for entry in self.list.borrow().iter() {
            parts.push(Part::of_arc(Kind::Timelines, entry, json_bytes));
        }
        self.inline.held(parts);
        let layout = self.heights.borrow().capacity() * size_of::<(u64, (f64, f64))>()
            + self.positions.borrow().capacity() * size_of::<(ide_thread::EntryId, usize)>()
            + self.rows.borrow().capacity() * size_of::<ide_thread::EntryId>();
        parts.push(Part::own(Kind::Layout, layout));
    }

    /// Whether some of the timeline shows on a screen: in front, and its window not covered or on another Space.
    fn is_seen(&self) -> bool {
        self.is_visible() && self.on_display()
    }

    /// Out of view: the table lets go of its rows, after noting where it was and whether it followed the end.
    fn park(&self) {
        if self.backlog.is_parked() || self.is_seen() || self.count() == 0 {
            return;
        }
        self.backlog.hold(self.follows());
        self.backlog.park(self.scroll.contentView().bounds().origin.y);
        self.table.reloadData();
        self.live.borrow_mut().clear();
        self.kept.clear();
        self.inline.clear();
        self.corrections.borrow_mut().clear();
        ide_core::memory::give_back_soon();
    }

    /// The tab closes: lets go of the cards and what they hold, which nothing shows again, even while something still
    /// holds the tab (E327).
    pub(crate) fn closed(&self) {
        self.live.borrow_mut().clear();
        self.kept.clear();
        self.inline.clear();
        self.corrections.borrow_mut().clear();
        self.figures.by_entry.borrow_mut().clear();
    }

    /// In view again: builds the cards in view, at the end if it followed it, else where it was.
    pub(super) fn unpark(&self) {
        if self.is_seen() {
            self.show_parked();
        }
    }

    fn show_parked(&self) {
        let Some(at) = self.backlog.unpark() else { return };
        let follows = self.backlog.follows();
        self.catch_up();
        if !follows {
            self.table.tile();
            self.scroll_ours(at);
        }
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
