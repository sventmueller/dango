//! The documents the user closed, which "Geschlossenen Tab wieder öffnen" brings back one by one where they stood
//! (E563).

use std::cell::RefCell;

use ide_layout::Tab;
use ide_window_model::closed::{Back, Closed, Entry, Stood};

use super::{Order, Tabs, Target};
use crate::editor::Whereabouts;
use crate::window::panes::Place;
use crate::window::tabs::Document;
use crate::window::{TabId, TabKind};

/// What opens a closed document again.
pub(super) struct Kept {
    tab: Tab,
    /// What names it while it is open.
    key: Option<String>,
    /// Where the user was in its text, for an editor.
    place: Option<Whereabouts>,
}

/// The documents of a window the user closed.
pub(super) type Stack = RefCell<Closed<Kept, TabId>>;

impl Tabs<'_> {
    /// Keeps how the documents `ids`, which the user closes, open again, but for those that cannot; asked while they
    /// still stand in their window tabs.
    pub(in crate::window) fn keep_closed(&self, ids: &[TabId]) {
        if self.controller.context().session().is_quitting() || self.controller.restoring().is_restoring() {
            return;
        }
        let mut standing = self.standing();
        for &id in ids {
            let (Some(index), Some((tab, document))) = (standing.iter().position(|other| *other == id), self.find(id))
            else {
                continue;
            };
            standing.remove(index);
            let Some(what) = self.kept(&document) else { continue };
            let split = tab
                .panes
                .is_split()
                .then(|| tab.panes.of_document(id).zip(tab.panes.place_of(id)));
            let stood = Stood::new(index, split.flatten()).beside(tab.panes.neighbours_of(id));
            self.state.closed.borrow_mut().push(Entry { what, id, stood });
        }
    }

    fn kept(&self, document: &Document) -> Option<Kept> {
        Some(Kept {
            tab: self.controller.restoring().kept_closed(document)?,
            key: document.key(),
            place: crate::editor::editor_of_tab(self.controller.context().editor(), self.controller, document.id)
                .map(|view| crate::editor::whereabouts(&view)),
        })
    }

    /// Whether the user closed a document that may open again.
    pub(in crate::window) fn has_closed(&self) -> bool {
        !self.state.closed.borrow().is_empty()
    }

    /// Forgets the closed documents, as the window takes up another folder.
    pub(super) fn forget_closed(&self) {
        self.state.closed.borrow_mut().clear();
    }

    /// Brings back the document the user closed last where it stood, past those that are open again and those whose
    /// file is gone.
    pub(in crate::window) fn reopen_closed(&self) {
        self.controller.restoring().finish();
        loop {
            let Some(entry) = self.pop_closed() else {
                return objc2_app_kit::NSBeep();
            };
            if self.bring_back(&entry) {
                return;
            }
        }
    }

    fn pop_closed(&self) -> Option<Entry<Kept, TabId>> {
        self.state.closed.borrow_mut().pop()
    }

    /// The file of the document `id`, which came back, turned out to be gone, so it goes and the one closed before it
    /// comes back in its stead.
    pub(in crate::window) fn skip_reopened(&self, id: TabId) {
        self.close_unasked(id);
        self.reopen_closed();
    }

    /// Opens the closed document `entry` again and brings it to the front; whether it opened.
    fn bring_back(&self, entry: &Entry<Kept, TabId>) -> bool {
        let is_open = |key: &String| self.with_key(key).is_some();
        if entry.what.key.as_ref().is_some_and(is_open) {
            return false;
        }
        let welcome = self.standing_in();
        let back = match welcome {
            Some(_) => Back::Panes(Place::Active),
            None => {
                let split = self.current().filter(|tab| tab.panes.is_split());
                let has_pane = |pane| split.as_ref().is_some_and(|tab| tab.panes.has(pane));
                match entry.stood.back(&self.standing(), has_pane) {
                    Back::Panes(place) => Back::Panes(self.beside_all_of(place, entry.stood.neighbours())),
                    back => back,
                }
            }
        };
        let last = self.state.last_id.get();
        self.controller.restoring().restore_editor_tabs(|| {
            let open = || (self.controller.restoring()).open_closed(&entry.what.tab, entry.what.place.as_ref());
            match (self.target_of(back), back) {
                (Some(target), _) => self.state.placing.at(target, open),
                (None, Back::Beside(id, order)) => self.state.placing.beside(id, order, open),
                (None, _) => open(),
            }
        });
        let id = TabId::new(last + 1);
        let Some(tab) = self.holding(id) else { return false };
        (self.state.closed.borrow_mut()).came_back(entry.id, &entry.stood, id, tab.panes.of_document(id));
        if let Some(welcome) = welcome {
            self.forget(&tab, welcome);
        }
        if let Back::Panes(place) = back
            && let Some(into) = anchor_of(place).and_then(|anchor| tab.panes.of_document(anchor))
        {
            self.settle_split_around(into);
        }
        tab.activate(id);
        crate::window::record::changed();
        true
    }

    /// The welcome page that is all the window shows, as after its last document closed; it makes room.
    fn standing_in(&self) -> Option<TabId> {
        match self.documents().as_slice() {
            [only] if only.kind == TabKind::Welcome => Some(only.id),
            _ => None,
        }
    }

    /// `place` beside the whole part of a split that holds `neighbours`, if it is as it was when the document closed.
    fn beside_all_of(&self, place: Place, neighbours: &[TabId]) -> Place {
        anchor_of(place)
            .and_then(|anchor| self.holding(anchor))
            .map_or(place, |tab| tab.panes.widened(place, neighbours))
    }

    /// The place among the panes of a window tab that `back` stands for; none for a window tab of its own.
    fn target_of(&self, back: Back<TabId>) -> Option<Target> {
        let (tab, place) = match back {
            Back::Panes(place) => {
                let tab = anchor_of(place).map_or_else(|| self.current(), |anchor| self.holding(anchor));
                (tab?, place)
            }
            Back::Beside(id, order) => {
                let tab = self.holding(id).filter(|tab| tab.panes.is_split())?;
                let pane = tab.panes.of_document(id)?;
                let at = tab.panes.documents_in(pane).iter().position(|other| other.id == id)?;
                (tab, Place::Into(pane, Some(at + usize::from(order == Order::After))))
            }
            Back::Anywhere => return None,
        };
        Some(Target::At(tab, place))
    }

    /// The documents but the previews that follow another, tab by tab in the order of the tab bar, pane by pane in a
    /// tab.
    fn standing(&self) -> Vec<TabId> {
        let mut standing = Vec::new();
        for tab in self.ordered() {
            let panes = tab
                .panes
                .all()
                .into_iter()
                .filter(|pane| !tab.panes.is_companion(*pane));
            standing.extend(panes.flat_map(|pane| super::ids_of(&tab.panes.documents_in(pane))));
        }
        standing
    }
}

/// The document `place` names, beside which a new pane goes.
fn anchor_of(place: Place) -> Option<TabId> {
    match place {
        Place::Beside { anchor, .. } | Place::Ahead { anchor, .. } | Place::Around { first: anchor, .. } => {
            Some(anchor)
        }
        Place::Active | Place::Into(..) => None,
    }
}
