//! The documents of a window and the native tabs they stand in, all behind [`Tabs`]: here adding a
//! document and placing it beside another, in a pane or in a tab of its own. What a document's tab says is in `marks`,
//! opening files in `files`, closing in `close`, what the user closed and may open again in `closed`, which tab is in
//! front in `front`, a split window in `split_mode`,
//! what the user does with the panes in `pane_commands`. What is decided without AppKit is in `ide_window_model`.

mod close;
mod closed;
mod files;
mod front;
mod marks;
mod pane_commands;
mod regroup;
mod split_mode;

pub(super) use close::Close;
pub(in crate::window) use front::documents_came_forward;
pub(crate) use front::open_palette;
pub(in crate::window) use ide_window_model::order::Order;
#[cfg(feature = "selftest")]
pub(crate) use pane_commands::selftest_probe;
pub(super) use pane_commands::side_with_option;

use std::cell::Cell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSView, NSWindow, NSWindowOrderingMode};

use crate::editor::Answer;

use super::panes::{PaneId, Place, Side};
use super::tabs::{Document, TabWindow};
use super::{TabId, TabKind, WindowController};
use ide_window_model::open::OpenTabs;
use ide_window_model::order;
use ide_window_model::placing::{Joins, Placing};

pub(super) fn ids_of(documents: &[Rc<Document>]) -> Vec<TabId> {
    documents.iter().map(|document| document.id).collect()
}

/// The window tabs of a window and where the next document goes.
#[derive(Default)]
pub(super) struct State {
    open: OpenTabs<TabWindow>,
    placing: Placing<Target, TabId>,
    closed: closed::Stack,
    /// The number of the document that opened last.
    last_id: Cell<u64>,
}

/// A window's tabs and documents with the state they own, through which the window and its parts reach them.
pub(crate) struct Tabs<'a> {
    controller: &'a WindowController,
    state: &'a State,
}

/// Where a document about to open goes instead of where it would by default.
#[derive(Clone)]
enum Target {
    /// Into a pane of a window tab, after its document in front.
    Into(Rc<TabWindow>, PaneId),
    /// To this place of a window tab, where a document that closed stood.
    At(Rc<TabWindow>, Place),
    /// Into a new pane at `side` of the pane that holds `anchor`; `companion` for a preview that follows it.
    Beside { anchor: TabId, side: Side, companion: bool },
}

/// On which side of a window AppKit puts a tab that goes to that side of its tab.
pub(in crate::window) fn ordering(order: Order) -> NSWindowOrderingMode {
    match order {
        Order::Before => NSWindowOrderingMode::Below,
        Order::After => NSWindowOrderingMode::Above,
    }
}

impl WindowController {
    pub(crate) fn tabs(&self) -> Tabs<'_> {
        Tabs {
            controller: self,
            state: &self.ivars().documents,
        }
    }
}

impl Tabs<'_> {
    /// Shows `view` as a document of `kind` and brings it to the front: where `open_beside` or `open_into` say, else
    /// in the active pane of the tab in front if that one is split or empty, else in a window tab of its own.
    /// `key` names what it shows, so `select_key` finds it again. The document's number.
    pub(crate) fn add(&self, kind: TabKind, key: Option<String>, title: &str, view: Retained<NSView>) -> TabId {
        let document = self.new_document(kind, key, title, view);
        let id = document.id;
        self.place(document);
        id
    }

    /// Shows `view` as the preview document, which takes the place of the one before, as a single click opens a
    /// file; an ordinary document when the user turned preview tabs off.
    pub(crate) fn add_preview(&self, kind: TabKind, key: Option<String>, title: &str, view: Retained<NSView>) -> TabId {
        if !ide_core::settings::Settings::load_user().get(&ide_ui_settings::keys::PREVIEW_TABS) {
            return self.add(kind, key, title, view);
        }
        let old = self.documents().into_iter().find(|doc| doc.is_preview());
        if let Some(old) = old {
            let tab = self.holding(old.id);
            let pane = tab.as_ref().and_then(|tab| tab.panes.of_document(old.id));
            match (tab, pane) {
                (Some(tab), Some(pane))
                    if crate::editor::may_close(self.controller, old.id, &close::no_again()) == Answer::Yes =>
                {
                    let index = tab.panes.documents_in(pane).iter().position(|doc| doc.id == old.id);
                    let document = self.new_document(kind, key, title, view);
                    document.set_preview(true);
                    let id = document.id;
                    tab.insert(document, Place::Into(pane, index));
                    self.forget(&tab, old.id);
                    self.bring_forward(&tab);
                    crate::window::record::changed();
                    return id;
                }
                _ => self.keep(old.id),
            }
        }
        let id = self.add(kind, key, title, view);
        if let Some((tab, document)) = self.find(id) {
            document.set_preview(true);
            tab.refresh();
        }
        id
    }

    pub(crate) fn with_key(&self, key: &str) -> Option<TabId> {
        self.documents()
            .into_iter()
            .find(|doc| doc.key().as_deref() == Some(key))
            .map(|doc| doc.id)
    }

    /// Whether the document `id` is still open, also in a window of a workspace off screen.
    pub(crate) fn holds(&self, id: TabId) -> bool {
        self.find(id).is_some()
    }

    /// The documents' numbers, tab by tab in the order of the tab bar, pane by pane in a tab.
    pub(crate) fn ids(&self) -> Vec<TabId> {
        self.documents().iter().map(|doc| doc.id).collect()
    }

    /// Runs `open`, which opens the preview of the document `anchor`, so that it shows in a new pane right of it,
    /// which follows that document and does not count as a split.
    pub(crate) fn open_companion(&self, anchor: TabId, open: impl FnOnce()) {
        self.state.placing.at(
            Target::Beside {
                anchor,
                side: Side::Right,
                companion: true,
            },
            open,
        );
    }

    /// Runs `open`, which opens a document, so that the document shows in `pane` of `tab`.
    pub(in crate::window) fn open_into(&self, tab: &Rc<TabWindow>, pane: PaneId, open: impl FnOnce()) {
        self.state.placing.at(Target::Into(tab.clone(), pane), open);
    }

    /// Runs `open`, which opens a document, so that the document shows in a new pane at `side` of the document
    /// `anchor`; the caller settles the split.
    fn open_split(&self, anchor: TabId, side: Side, open: impl FnOnce()) {
        self.state.placing.at(
            Target::Beside {
                anchor,
                side,
                companion: false,
            },
            open,
        );
    }

    /// Runs `open`, which opens a document, so that it gets a window tab of its own also while the tab in front is
    /// split.
    fn in_window_tab_of_its_own(&self, open: impl FnOnce()) {
        let tab = self.new_after_front();
        let first = tab.panes.active();
        self.open_into(&tab, first, open);
        if tab.is_empty() {
            tab.window().close();
        }
    }

    /// Runs `open`, which makes something new as the "+" menu does, so that a window tab it gets goes to the end of
    /// the tab bar, as Safari's "+" does.
    pub(in crate::window) fn at_end<R>(&self, open: impl FnOnce() -> R) -> R {
        self.state.placing.at_end(open)
    }

    /// Runs `open`, which opens a document, so that a window tab it gets goes right after the document `id`, or right
    /// before it with `after` false.
    pub(crate) fn open_beside(&self, id: TabId, after: bool, open: impl FnOnce()) {
        let order = if after { Order::After } else { Order::Before };
        self.state.placing.beside(id, order, open);
    }

    /// Runs `open`, which opens a document, so that the document gets a window tab of its own after the one in front,
    /// which keeps its place and the keyboard.
    pub(crate) fn open_quietly<R>(&self, open: impl FnOnce() -> R) -> R {
        self.state.placing.quietly(open)
    }

    /// Runs `open`, which opens documents, and leaves the window behind the one in front of it, as AppKit orders a
    /// window in as another joins its tab group.
    pub(crate) fn open_in_place(&self, open: impl FnOnce()) {
        let above = self.window_above();
        self.state.placing.behind(open);
        if let Some(above) = above.filter(|above| above.isVisible())
            && let Some(window) = self.controller.window().filter(|window| window.isVisible())
        {
            window.orderWindow_relativeTo(NSWindowOrderingMode::Below, above.windowNumber());
        }
    }

    /// The app's window right in front of this one on screen.
    fn window_above(&self) -> Option<Retained<NSWindow>> {
        let ordered = objc2_app_kit::NSApplication::sharedApplication(self.controller.mtm()).orderedWindows();
        (ordered.iter().filter(|window| window.isVisible()))
            .take_while(|window| !self.owns(window))
            .last()
    }

    fn new_document(&self, kind: TabKind, key: Option<String>, title: &str, view: Retained<NSView>) -> Rc<Document> {
        let id = self.state.last_id.get() + 1;
        self.state.last_id.set(id);
        Document::new(self.controller, TabId::new(id), kind, key, title, view)
    }

    /// A new window tab of this window, not yet in its tab group, which `place` puts on screen before it has content.
    pub(in crate::window) fn new_window(&self, place: impl FnOnce(&NSWindow)) -> Rc<TabWindow> {
        let tab = TabWindow::new(self.controller, &self.controller.tabbing_identifier(), None, place);
        self.controller.folder().update_title_of(&tab.window());
        self.state.open.add(tab.clone());
        tab
    }

    /// A new window tab after the one in front, in its tab group, for the layout to fill.
    pub(in crate::window) fn new_after_front(&self) -> Rc<TabWindow> {
        let tab = self.new_window(|_| {});
        self.attach(&tab);
        tab
    }

    /// Shows `document` where `add` says.
    fn place(&self, document: Rc<Document>) {
        if self.state.placing.is_quiet() && self.current().is_some_and(|front| !front.is_empty()) {
            let tab = self.new_after_front();
            tab.insert(document, Place::Active);
            tab.refresh();
            crate::window::record::changed();
            return;
        }
        if let Some((tab, place, anchor)) = self.targeted() {
            tab.insert(document, place);
            if let Some(anchor) = anchor {
                tab.mark_focused(anchor);
            }
            self.bring_forward(&tab);
            crate::window::record::changed();
            return;
        }
        let tab = match self.current() {
            Some(front) if front.is_empty() || front.panes.is_split() => {
                front.insert(document, Place::Active);
                front
            }
            _ => {
                let tab = self.new_window(|_| {});
                tab.insert(document, Place::Active);
                self.attach(&tab);
                tab
            }
        };
        self.bring_forward(&tab);
        crate::window::record::changed();
    }

    /// The tab and the place in it where the document about to open was asked to go, if both still exist, with the
    /// document it goes beside.
    fn targeted(&self) -> Option<(Rc<TabWindow>, Place, Option<TabId>)> {
        match self.state.placing.target()? {
            Target::Beside {
                anchor,
                side,
                companion,
            } => {
                let place = Place::Beside {
                    anchor,
                    side,
                    companion,
                };
                Some((self.holding(anchor)?, place, Some(anchor)))
            }
            Target::Into(tab, pane) => {
                let open = self.state.open.holds(&tab) && tab.panes.has(pane);
                open.then_some((tab, Place::Into(pane, None), None))
            }
            Target::At(tab, place) => self.state.open.holds(&tab).then_some((tab, place, None)),
        }
    }

    /// Puts `tab` into the tab group of the tab in front, after it, or where `at_end` or `open_beside` says.
    fn attach(&self, tab: &Rc<TabWindow>) {
        let Some(front) = self.current() else { return };
        let placing = &self.state.placing;
        let beside = placing.named().and_then(|id| self.holding(id));
        let joins = placing.joins(beside.is_some());
        let named = beside.as_ref().unwrap_or(&front);
        // A tab kept off screen in no place among the others goes to the end.
        let (anchor, order) = match joins {
            Joins::Beside(order) => (named, order),
            Joins::Last => (tab, Order::After),
            Joins::Front => (&front, Order::After),
        };
        // A workspace off screen groups its tabs only when it comes back; AppKit frees a group that regrouping empties
        // while a window still points at it.
        if self.controller.workspace().place_away(tab, anchor, order) {
            return;
        }
        let target = match joins {
            Joins::Beside(_) => named.window(),
            Joins::Last => (front.window().tabbedWindows())
                .and_then(|tabbed| tabbed.iter().last())
                .unwrap_or_else(|| front.window()),
            Joins::Front => front.window(),
        };
        // A tab out of view keeps the place it had before the user moved the window, and AppKit moves the whole group
        // to the place of the tab a new one joins.
        if !self.controller.workspace().in_full_screen() {
            target.setFrame_display(front.window().frame(), false);
        }
        target.addTabbedWindow_ordered(&tab.window(), ordering(order));
    }
}
