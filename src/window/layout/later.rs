//! The window tabs of a layout behind the one in front, opened one per frame once the window showed its first, so the
//! window appears before all its tabs are built.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_layout::{Editor, Tab, Welcome, WindowTab};
use objc2::DefinedClass;
use objc2::rc::Retained;
use objc2_app_kit::NSWindowOrderingMode;
use objc2_foundation::NSRect;

use super::{Document, Documents, restore_tab};
use crate::context::AppContext;
use crate::util::FlagGuard;
use crate::window::documents::ids_of;
use crate::window::tabs::TabWindow;
use crate::window::{TabId, WindowController, WindowId};

/// The saved tabs of a window that wait for a frame of their own.
#[derive(Default)]
pub(in crate::window) struct Waiting {
    /// Which restore the scheduled steps belong to; a later restore or a cancel leaves theirs behind.
    round: Cell<u64>,
    /// A tab is being opened, which a save or a finish on demand reaches in the middle of.
    busy: Cell<bool>,
    later: RefCell<Option<Later>>,
    /// Where the window stands until every tab is open and its tab group settled.
    place: Cell<Option<NSRect>>,
    /// The conversation of the saved tab in front when it did not open, which the server may still open.
    pub(super) lost_front: RefCell<Option<String>>,
}

/// The documents each opened tab of a layout started with, by the tab's index in the layout.
pub(super) type Started = Vec<(usize, Vec<TabId>)>;

/// What opening the waiting tabs needs.
pub(super) struct Later {
    pub(super) root: PathBuf,
    pub(super) trusted: bool,
    pub(super) font_size: f64,
    /// The tabs still to open, by their index in the layout, in its order.
    pub(super) tabs: VecDeque<(usize, WindowTab)>,
    pub(super) opened: Started,
}

/// Keeps `later` for `controller`'s window and opens its first tab once the window committed its next frame.
pub(super) fn wait(controller: &WindowController, later: Later) {
    let waiting = &controller.ivars().documents.later;
    let round = waiting.round.get() + 1;
    waiting.round.set(round);
    *waiting.later.borrow_mut() = Some(later);
    let (cx, window) = (Rc::clone(controller.context()), controller.id());
    crate::util::after_frame(move || step(&cx, window, round));
}

fn step(cx: &Rc<AppContext>, window: WindowId, round: u64) {
    let Some(controller) = cx.windows().get(window.get()) else {
        return;
    };
    let waiting = &controller.ivars().documents.later;
    if waiting.round.get() != round {
        return;
    }
    if controller.ivars().closed.get() {
        controller.restoring().cancel();
        return;
    }
    let cx = Rc::clone(cx);
    if open_next(&controller) {
        crate::util::after_frame(move || step(&cx, window, round));
    } else {
        crate::server_tabs::follow(&cx);
        settle(&cx, window, round);
    }
}

/// Holds the window's place a last time once its next frame is committed, as the tab group settles the sizes of its
/// windows once more after the last one joined it.
fn settle(cx: &Rc<AppContext>, window: WindowId, round: u64) {
    let cx = Rc::clone(cx);
    crate::util::after_frame(move || {
        if let Some(controller) = cx.windows().get(window.get())
            && controller.ivars().documents.later.round.get() == round
        {
            hold_place(&controller);
            controller.ivars().documents.later.place.set(None);
            // A tab that joined while the launch still built other windows can keep the zero width it grows from.
            crate::window::documents::regroup_tabs(&controller);
        }
    });
}

/// Settles `controller`'s window, all of whose tabs opened at once.
pub(super) fn opened_at_once(controller: &WindowController) {
    let round = controller.ivars().documents.later.round.get();
    settle(controller.context(), controller.id(), round);
}

/// Opens the next waiting tab where the layout had it, behind the tab in front; whether tabs still wait.
fn open_next(controller: &WindowController) -> bool {
    let waiting = &controller.ivars().documents.later;
    if waiting.busy.get() || controller.restoring().restoring_editor_tabs() {
        return controller.restoring().later();
    }
    let next = {
        let mut later = waiting.later.borrow_mut();
        let Some(state) = later.as_mut() else { return false };
        match state.tabs.pop_front() {
            Some((index, saved)) => (index, saved, state.root.clone(), state.trusted, state.font_size),
            None => {
                *later = None;
                return false;
            }
        }
    };
    let (index, saved, root, trusted, font_size) = next;
    let _busy = FlagGuard::raise(&waiting.busy);
    let front = controller.current_tab();
    let mut editor = |controller: &WindowController, document: Document| match document {
        // The user may have opened the file in the meantime.
        Document::File(path) => {
            controller.tab_with_key(&path.to_string_lossy()).is_none()
                && controller.restoring().restore_editor(path, font_size).is_some()
        }
        Document::Untitled(_) => false,
    };
    let editor: &mut super::Opener = &mut editor;
    let opener = Documents {
        root: &root,
        trusted,
        editor: RefCell::new(editor),
    };
    let mut built = None;
    controller.restoring().restore_behind(|| {
        let tab = new_tab_at(controller, index);
        if restore_tab(controller, &opener, &saved, &tab).is_some() {
            built = Some(tab);
        }
    });
    keep_in_front(front.as_ref());
    if let Some(tab) = built {
        let ids = ids_of(&tab.documents());
        if let Some(state) = waiting.later.borrow_mut().as_mut() {
            state.opened.push((index, ids));
        }
        controller.settle_restored_tab(&tab);
        controller.list_front_tabs();
    }
    hold_place(controller);
    controller.restoring().later()
}

/// AppKit may bring a tab added to the group to the front, which the one the user sees stays.
fn keep_in_front(front: Option<&Rc<TabWindow>>) {
    let Some(front) = front else { return };
    if let Some(group) = front.window().tabGroup()
        && group
            .selectedWindow()
            .is_none_or(|selected| Retained::as_ptr(&selected) != Retained::as_ptr(&front.window()))
    {
        group.setSelectedWindow(Some(&front.window()));
    }
}

/// A new window tab in the tab group, after the tabs of the layout's earlier tabs, else before those of its later ones.
fn new_tab_at(controller: &WindowController, index: usize) -> Rc<TabWindow> {
    let opened = controller
        .ivars()
        .documents
        .later
        .later
        .borrow()
        .as_ref()
        .map(|state| state.opened.clone())
        .unwrap_or_default();
    let ordered = controller.ordered_tabs();
    let holding = |ids: &[TabId]| {
        ordered
            .iter()
            .filter(|tab| tab.documents().iter().any(|document| ids.contains(&document.id)))
            .cloned()
            .collect::<Vec<_>>()
    };
    let mut before: Vec<&(usize, Vec<TabId>)> = opened.iter().filter(|(at, _)| *at < index).collect();
    before.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    let mut after: Vec<&(usize, Vec<TabId>)> = opened.iter().filter(|(at, _)| *at > index).collect();
    after.sort_by_key(|(at, _)| *at);
    let anchor = before
        .iter()
        .find_map(|(_, ids)| {
            holding(ids)
                .last()
                .cloned()
                .map(|tab| (tab, NSWindowOrderingMode::Above))
        })
        .or_else(|| {
            after.iter().find_map(|(_, ids)| {
                holding(ids)
                    .first()
                    .cloned()
                    .map(|tab| (tab, NSWindowOrderingMode::Below))
            })
        })
        .or_else(|| controller.current_tab().map(|tab| (tab, NSWindowOrderingMode::Above)));
    let tab = controller.new_tab_window(|_| {});
    if let Some((anchor, ordering)) = anchor
        && !crate::window::workspaces::place_away(controller, &tab, &anchor, ordering)
    {
        anchor.window().addTabbedWindow_ordered(&tab.window(), ordering);
    }
    tab
}

/// Keeps the window where it stands while its tabs open.
pub(super) fn keep_place(controller: &WindowController) {
    let place = controller.window().map(|window| window.frame());
    controller.ivars().documents.later.place.set(place);
}

/// Puts the window back where it stood when its tabs began to open: a window added to the tab group takes on its
/// own content's size, and the group follows it.
pub(super) fn hold_place(controller: &WindowController) {
    if let Some(place) = controller.ivars().documents.later.place.get()
        && !controller.workspace().is_away()
        && !controller.workspace().in_full_screen()
        && let Some(window) = controller.window()
        && window.frame() != place
    {
        window.setFrame_display(place, true);
    }
}

impl Waiting {
    /// The window moved to `place`, as a workspace that takes another's does, which tabs still opening leave it at.
    pub(in crate::window) fn moved_to_place(&self, place: NSRect) {
        if self.place.get().is_some() {
            self.place.set(Some(place));
        }
    }
}

/// What comes back of a window's layout after its first frame: the tabs that wait and the editors that load late.
pub(crate) struct Restoring<'a> {
    pub(in crate::window) controller: &'a WindowController,
    waiting: &'a Waiting,
}

impl WindowController {
    pub(crate) fn restoring(&self) -> Restoring<'_> {
        Restoring {
            controller: self,
            waiting: &self.ivars().documents.later,
        }
    }
}

impl Restoring<'_> {
    /// The conversation of the saved tab in front that did not open, once.
    pub(crate) fn take_lost_front(&self) -> Option<String> {
        self.waiting.lost_front.take()
    }

    /// Whether saved tabs of the window still wait to open.
    pub(crate) fn later(&self) -> bool {
        self.controller
            .ivars()
            .documents
            .later
            .later
            .borrow()
            .as_ref()
            .is_some_and(|state| !state.tabs.is_empty())
    }

    /// Whether a waiting tab shows the file at `path`, which it opens with.
    pub(crate) fn restores_later(&self, path: &Path) -> bool {
        self.waits_with(|document| document.read::<Editor>().is_some_and(|editor| editor.path == path))
    }

    /// Whether a waiting tab shows the welcome page, which it opens with in its place.
    pub(crate) fn restores_welcome_later(&self) -> bool {
        self.waits_with(Tab::is::<Welcome>)
    }

    fn waits_with(&self, shows: impl Fn(&Tab) -> bool) -> bool {
        self.controller
            .ivars()
            .documents
            .later
            .later
            .borrow()
            .as_ref()
            .is_some_and(|state| state.tabs.iter().flat_map(|(_, saved)| saved.documents()).any(shows))
    }

    /// Opens every waiting tab now, for a command that needs all of them.
    pub(crate) fn finish(&self) {
        let waiting = self.waiting;
        if waiting.busy.get() || self.restoring_editor_tabs() {
            return;
        }
        while open_next(self.controller) {}
    }

    /// Forgets the waiting tabs, as the window closes or gets other documents.
    pub(in crate::window) fn cancel(&self) {
        let waiting = self.waiting;
        waiting.round.set(waiting.round.get() + 1);
        waiting.later.borrow_mut().take();
        waiting.place.set(None);
    }

    /// The waiting tabs by their index in the layout, and the documents each opened one started with, for a save.
    pub(super) fn waiting_tabs(&self) -> (Vec<(usize, WindowTab)>, Started) {
        match self.waiting.later.borrow().as_ref() {
            Some(state) => (state.tabs.iter().cloned().collect(), state.opened.clone()),
            None => (Vec::new(), Vec::new()),
        }
    }
}
