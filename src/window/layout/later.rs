//! The window tabs of a layout behind the one in front, opened one per frame once the window showed its first, so the
//! window appears before all its tabs are built.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use ide_layout::{Editor, Tab, Welcome};
use objc2::rc::Retained;
use objc2_foundation::NSRect;

use super::{Document, Documents, Restoring, restore_tab};
use crate::window::AppContext;
use crate::window::documents::{Order, ids_of, ordering};
use crate::window::tabs::TabWindow;
use crate::window::{TabId, WindowController, WindowId};
use ide_window_model::waiting::{self, Later, Opening};

/// Keeps `later` for `controller`'s window and opens its first tab once the window committed its next frame.
pub(super) fn wait(controller: &WindowController, later: Later<TabId>) {
    let round = controller.restoring().state.waiting.begin(later);
    let (cx, window) = (Rc::clone(controller.context()), controller.id());
    crate::util::after_frame(move || step(&cx, window, round));
}

fn step(cx: &Rc<AppContext>, window: WindowId, round: u64) {
    let Some(controller) = cx.windows().get(window.get()) else {
        return;
    };
    let restoring = controller.restoring();
    if restoring.state.waiting.round() != round {
        return;
    }
    if controller.is_closed() {
        restoring.cancel();
        return;
    }
    let cx = Rc::clone(cx);
    if restoring.open_next() {
        crate::util::after_frame(move || step(&cx, window, round));
    } else {
        cx.beyond().server_tabs.follow(&cx);
        settle(&cx, window, round);
    }
}

/// Holds the window's place a last time once its next frame is committed, as the tab group settles the sizes of its
/// windows once more after the last one joined it.
fn settle(cx: &Rc<AppContext>, window: WindowId, round: u64) {
    let cx = Rc::clone(cx);
    crate::util::after_frame(move || {
        if let Some(controller) = cx.windows().get(window.get())
            && controller.restoring().state.waiting.round() == round
        {
            controller.restoring().hold_place();
            controller.restoring().state.waiting.set_place(None);
            // A tab that joined while the launch still built other windows can keep the zero width it grows from.
            controller.tabs().regroup();
        }
    });
}

/// Settles `controller`'s window, all of whose tabs opened at once.
pub(super) fn opened_at_once(controller: &WindowController) {
    let round = controller.restoring().state.waiting.round();
    settle(controller.context(), controller.id(), round);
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

impl Restoring<'_> {
    /// Opens the next waiting tab where the layout had it, behind the tab in front; whether tabs still wait.
    fn open_next(&self) -> bool {
        let (controller, waiting) = (self.controller, &self.state.waiting);
        if waiting.is_busy() || self.is_restoring() {
            return self.later();
        }
        let Some((index, saved, opening)) = waiting.next() else {
            return false;
        };
        let Opening {
            root,
            trusted,
            font_size,
        } = opening;
        let _busy = waiting.open();
        let tabs = controller.tabs();
        let front = tabs.current();
        let mut editor = |controller: &WindowController, document: Document| match document {
            // The user may have opened the file in the meantime.
            Document::File(path) => {
                controller.tabs().with_key(&path.to_string_lossy()).is_none()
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
        self.restore_behind(|| {
            let tab = self.new_tab_at(index);
            if restore_tab(controller, &opener, &saved, &tab).is_some() {
                built = Some(tab);
            }
        });
        keep_in_front(front.as_ref());
        if let Some(tab) = built {
            waiting.opened(index, ids_of(&tab.documents()));
            tabs.settle_restored_tab(&tab);
            tabs.list_fronts();
        }
        self.hold_place();
        self.later()
    }

    /// A new window tab in the tab group, where the tab at `index` of the layout goes.
    fn new_tab_at(&self, index: usize) -> Rc<TabWindow> {
        let tabs = self.controller.tabs();
        let (_, opened) = self.state.waiting.tabs();
        let ordered = tabs.ordered();
        let documents: Vec<Vec<TabId>> = ordered.iter().map(|tab| ids_of(&tab.documents())).collect();
        let anchor = waiting::place_among(index, &opened, &documents)
            .and_then(|(at, order)| Some((ordered.get(at)?.clone(), order)))
            .or_else(|| tabs.current().map(|tab| (tab, Order::After)));
        let tab = tabs.new_window(|_| {});
        if let Some((anchor, order)) = anchor
            && !self.controller.workspace().place_away(&tab, &anchor, order)
        {
            anchor.window().addTabbedWindow_ordered(&tab.window(), ordering(order));
        }
        tab
    }

    /// Keeps the window where it stands while its tabs open.
    pub(super) fn keep_place(&self) {
        let place = self.controller.window().map(|window| window.frame());
        self.state.waiting.set_place(place);
    }

    /// Puts the window back where it stood when its tabs began to open: a window added to the tab group takes on its
    /// own content's size, and the group follows it.
    pub(super) fn hold_place(&self) {
        let workspace = self.controller.workspace();
        if let Some(place) = self.state.waiting.place()
            && !workspace.is_away()
            && !workspace.in_full_screen()
            && let Some(window) = self.controller.window()
            && window.frame() != place
        {
            window.setFrame_display(place, true);
        }
    }

    /// The window moves to `place`, as a workspace that takes another's does, which tabs still opening leave it at.
    pub(in crate::window) fn moves_to(&self, place: NSRect) {
        self.state.waiting.moved_to(place);
    }

    /// The conversation of the saved tab in front that did not open, once.
    pub(crate) fn take_lost_front(&self) -> Option<String> {
        self.state.waiting.take_lost_front()
    }

    /// Whether saved tabs of the window still wait to open.
    pub(crate) fn later(&self) -> bool {
        self.state.waiting.is_waiting()
    }

    /// Whether a waiting tab shows the file at `path`, which it opens with.
    pub(crate) fn restores_later(&self, path: &Path) -> bool {
        let shows = |document: &Tab| document.read::<Editor>().is_some_and(|editor| editor.path == path);
        self.state.waiting.waits_with(shows)
    }

    /// Whether a waiting tab shows the welcome page, which it opens with in its place.
    pub(crate) fn restores_welcome_later(&self) -> bool {
        self.state.waiting.waits_with(Tab::is::<Welcome>)
    }

    /// Opens every waiting tab now, for a command that needs all of them.
    pub(crate) fn finish(&self) {
        if self.state.waiting.is_busy() || self.is_restoring() {
            return;
        }
        while self.open_next() {}
    }

    /// Forgets the waiting tabs, as the window closes or gets other documents.
    pub(in crate::window) fn cancel(&self) {
        self.state.waiting.cancel();
    }
}
