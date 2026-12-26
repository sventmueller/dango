//! A timeline out of view for a while lets go of the cards it built; their heights stay, so coming back builds only
//! the cards in view, at the place it showed. A window covered by others or on another Space is out of view too.

use std::rc::Weak;
use std::time::Duration;

use ide_core::memory::held::{Kind, Part, json_bytes};

use super::{Timeline, TimelineOwner};

/// How long a timeline stays out of view before it lets go of its cards.
const PARK_AFTER: Duration = Duration::from_secs(30);

impl Timeline {
    /// Lets the timeline of `owner` let go of its cards once it stayed out of view, and build them again when it shows,
    /// which also starts a restored session that waited for it.
    pub(crate) fn watch(&self, owner: Weak<dyn TimelineOwner>) {
        let (came, away) = (owner.clone(), owner);
        crate::in_view::watch_view(
            self.view(),
            move || {
                if let Some(owner) = came.upgrade() {
                    owner.timeline().unpark();
                    owner.came_into_view();
                }
            },
            Some((
                PARK_AFTER,
                Box::new(move || {
                    if let Some(owner) = away.upgrade() {
                        owner.timeline().park();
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
        self.screen.is_seen()
    }

    /// Lets go of the cards now, as staying out of view does, under memory pressure; a timeline in view keeps them.
    pub(crate) fn relieve(&self) {
        self.park();
        self.forget_pictures();
    }

    /// Lets go of the decoded pictures, which the views that show them keep.
    fn forget_pictures(&self) {
        self.inputs.borrow().pictures.clear();
    }

    /// The entries, counted once however many timelines, cards and bridges share them, a version the thread replaced
    /// that a card still holds apart; and the layout kept for the rows.
    pub(crate) fn held(&self, parts: &mut Vec<Part>) {
        let entries = self.entries.borrow();
        for entry in entries.rows() {
            parts.push(Part::of_arc(Kind::Timelines, entry, json_bytes));
        }
        self.stock.held(parts);
        let layout = self.heights.borrow().layout_bytes() + entries.layout_bytes();
        parts.push(Part::own(Kind::Layout, layout));
    }

    /// Out of view: the table lets go of its rows, after noting where it was and whether it followed the end.
    fn park(&self) {
        if self.backlog.is_parked() || self.screen.is_seen() || self.count() == 0 {
            return;
        }
        self.backlog.hold(self.follows());
        self.backlog.park(self.screen.bounds().origin.y);
        self.table.reloadData();
        self.stock.let_go();
        self.forget_pictures();
        self.heights.borrow_mut().forget_corrections();
        ide_core::memory::give_back_soon();
    }

    /// The tab closes: lets go of the cards and what they hold, which nothing shows again, even while something still
    /// holds the tab.
    pub(crate) fn closed(&self) {
        self.stock.close();
        self.forget_pictures();
        self.close_pinned();
        self.heights.borrow_mut().forget_corrections();
    }

    /// In view again: builds the cards in view, at the end if it followed it, else where it was.
    pub(super) fn unpark(&self) {
        if self.screen.is_seen() {
            self.show_parked();
        }
    }

    fn show_parked(&self) {
        let Some(at) = self.backlog.unpark() else { return };
        let follows = self.backlog.follows();
        self.catch_up();
        if !follows {
            self.screen.return_to(at);
        }
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
