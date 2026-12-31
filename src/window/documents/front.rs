//! Which window tab of a window is in front, the order of its tabs and finding the tab of a window, a notification or
//! a document; the sidebar moving into the tab that comes to the front.

use std::collections::HashMap;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::{NSTextView, NSView, NSWindow, NSWindowTabGroup};
use objc2_foundation::NSNotification;

use super::{Tabs, order};
use crate::window::tabs::{Document, TabWindow};
use crate::window::{TabId, WindowController, tabs};

/// Opens the palette over the content of `controller`'s window tab in front with `entries` and `placeholder` in its
/// field, as the command palette opens; `chosen` gets the tag of the entry chosen.
pub(crate) fn open_palette(
    controller: &WindowController,
    placeholder: &str,
    entries: Vec<ide_ui_terminal::palette::Entry>,
    chosen: fn(usize),
) {
    if let Some(tab) = controller.tabs().current() {
        let terminals = controller.context().terminals().views();
        ide_ui_terminal::palette::open_over_with(terminals, tab.content(), placeholder, entries, chosen);
    }
}

/// Another document may have come to the front of its pane or its window: an AI conversation shows what it held back
/// while out of view, and the rest catches up as [`Tabs::came_forward`] does.
pub(in crate::window) fn documents_came_forward(controller: &WindowController) {
    ide_ui_agent::show_pending(controller.context().agent(), controller);
    controller.tabs().came_forward();
    front_of_central_changed(controller);
}

/// The overview in the sidebar marks its row of the conversation while that is in front.
fn front_of_central_changed(controller: &WindowController) {
    if controller.workspace().is_central() {
        ide_ui_central::front_changed();
    }
}

/// Gives the keyboard focus to the document in front of `tab` as its window shows for the first time, to the text to
/// write in if it has one: AppKit would pick the first view that takes it, such as a message or the commit message.
fn focus_first_time(tab: &TabWindow) {
    let window = tab.window();
    let writes = |view: &NSView| view.downcast_ref::<NSTextView>().is_some_and(|text| text.isEditable());
    let focus = window
        .firstResponder()
        .and_then(|responder| responder.downcast::<NSView>().ok());
    let first = tab.shows_first_time();
    let target = tab.focused().and_then(|doc| {
        if first {
            tabs::first_responder_in(&doc.view)
        } else {
            doc.focus_target()
        }
    });
    if let Some(target) = target
        && focus.is_none_or(|focus| first && writes(&target) && !writes(&focus))
    {
        window.makeFirstResponder(Some(&target));
    }
}

impl Tabs<'_> {
    /// The document commands act on: the focused one of the tab in front.
    pub(crate) fn selected(&self) -> Option<TabId> {
        self.current()?.focused().map(|doc| doc.id)
    }

    /// Brings the document `id` to the front; the keyboard focus stays where it is in its tab.
    pub(crate) fn select(&self, id: TabId) {
        if let Some(tab) = self.holding(id) {
            tab.mark_focused(id);
            self.bring_forward(&tab);
            documents_came_forward(self.controller);
        }
    }

    /// Brings the document showing `key` to the front; whether there is one.
    pub(crate) fn select_key(&self, key: &str) -> bool {
        let found = self.with_key(key);
        if let Some(id) = found {
            self.select(id);
        }
        found.is_some()
    }

    pub(in crate::window) fn select_relative(&self, next: bool) {
        self.controller.restoring().finish();
        let Some(front) = self.current() else { return };
        let Some(tabbed) = front.window().tabbedWindows() else {
            return;
        };
        let windows: Vec<Retained<NSWindow>> = tabbed.iter().collect();
        let Some(at) = windows.iter().position(|w| std::ptr::eq(&**w, &*front.window())) else {
            return;
        };
        let target = windows.get(order::step(at, windows.len(), next));
        if let Some(target) = target.and_then(|window| self.of_window(window)) {
            self.bring_forward(&target);
        }
    }

    /// The window tab in front, which has the sidebar.
    pub(in crate::window) fn current(&self) -> Option<Rc<TabWindow>> {
        self.state.open.front()
    }

    /// Counts `tab` as the one in front without showing it, as while a layout comes back.
    pub(in crate::window) fn count_as_current(&self, tab: Option<Rc<TabWindow>>) {
        self.state.open.set_front(tab);
    }

    /// The window tabs, in the order they opened.
    pub(in crate::window) fn all(&self) -> Vec<Rc<TabWindow>> {
        self.state.open.all()
    }

    /// The window tab whose window is at the address `window`, which a callback for later carries instead of the
    /// window.
    pub(in crate::window) fn at(&self, window: usize) -> Option<Rc<TabWindow>> {
        self.state
            .open
            .find(|tab| Retained::as_ptr(&tab.window()) as usize == window)
    }

    pub(in crate::window) fn of_window(&self, window: &NSWindow) -> Option<Rc<TabWindow>> {
        self.state.open.find(|tab| std::ptr::eq(&*tab.window(), window))
    }

    pub(in crate::window) fn of_notification(&self, notification: &NSNotification) -> Option<Rc<TabWindow>> {
        let object = notification.object()?;
        let window = object.downcast_ref::<NSWindow>()?;
        self.of_window(window)
    }

    pub(in crate::window) fn holding(&self, id: TabId) -> Option<Rc<TabWindow>> {
        self.state.open.find(|tab| tab.holds(id))
    }

    pub(in crate::window) fn find(&self, id: TabId) -> Option<(Rc<TabWindow>, Rc<Document>)> {
        let tab = self.holding(id)?;
        let document = tab.document(id)?;
        Some((tab, document))
    }

    pub(crate) fn owns(&self, window: &NSWindow) -> bool {
        self.of_window(window).is_some()
    }

    /// The windows of the tabs, in the order of the tab bar.
    pub(crate) fn windows(&self) -> Vec<Retained<NSWindow>> {
        self.ordered().iter().map(|tab| tab.window()).collect()
    }

    /// The window tabs in the order of their tab bars, tab group by tab group.
    pub(in crate::window) fn ordered(&self) -> Vec<Rc<TabWindow>> {
        let tabs = self.all();
        // Off screen the windows are out of their tab group, which kept its order.
        if let Some(ordered) = self.controller.workspace().order_off_screen(&tabs) {
            return ordered;
        }
        order::by_group(
            &tabs,
            |tab| Retained::as_ptr(&tab.window()),
            |tab| {
                tab.window().tabbedWindows().map_or_else(
                    || vec![Retained::as_ptr(&tab.window())],
                    |tabbed| tabbed.iter().map(|window| Retained::as_ptr(&window)).collect(),
                )
            },
        )
    }

    /// The documents, tab by tab in the order of the tab bar.
    pub(in crate::window) fn documents(&self) -> Vec<Rc<Document>> {
        self.ordered().iter().flat_map(|tab| tab.documents()).collect()
    }

    /// Brings `tab` to the front of its tab group and gives it the sidebar.
    pub(in crate::window) fn bring_forward(&self, tab: &Rc<TabWindow>) {
        let _interval = ide_core::signpost::begin(ide_core::signpost::name!("tab"));
        if self.controller.restoring().is_restoring() {
            self.state.open.set_front(Some(tab.clone()));
            return;
        }
        if !self.controller.workspace().is_away()
            && let Some(group) = tab.window().tabGroup()
        {
            group.setSelectedWindow(Some(&tab.window()));
        }
        // A tab draws the icon of its attributed title only when it gets the title in its tab group.
        tab.refresh();
        if self.current().is_some_and(|current| current.window().isVisible()) || tab.window().isVisible() {
            if !self.state.placing.stays_behind() {
                tab.window().makeKeyAndOrderFront(None);
            }
            self.sync_tab_bar(tab);
        }
        self.make_current(tab);
        crate::window::record::changed();
    }

    /// Makes the tab the group shows the one in front, after AppKit picked another, as a closed tab leaves.
    pub(super) fn follow_selection(&self) {
        let selected = self.current().and_then(|tab| tab.window().tabGroup()?.selectedWindow());
        if let Some(tab) = selected.and_then(|window| self.of_window(&window)) {
            self.make_current(&tab);
        }
    }

    /// Makes `tab` the one in front: the sidebar moves into it at the width it had, with only the page of the panel
    /// that shows. The tab it leaves keeps a picture of it while its window stays on screen beside; a tab that comes
    /// on screen later without coming to the front gets its picture then.
    pub(in crate::window) fn make_current(&self, tab: &Rc<TabWindow>) {
        if self.controller.restoring().is_restoring() {
            return;
        }
        let previous = self.current();
        if previous.as_ref().is_some_and(|previous| Rc::ptr_eq(previous, tab)) {
            self.controller.restoring().load_editors_of(tab);
            self.list_fronts();
            return;
        }
        let _interval = ide_core::signpost::begin(ide_core::signpost::name!("tab front"));
        self.controller.mark_action();
        let collapsed = previous
            .as_ref()
            .is_some_and(|previous| self.controller.sidebar().leaves(previous, tab));
        self.state.open.set_front(Some(tab.clone()));
        self.controller.sidebar().joins(tab, collapsed);
        focus_first_time(tab);
        self.controller.restoring().load_editors_of(tab);
        self.list_fronts();
        front_of_central_changed(self.controller);
    }

    /// Another tab may have come to the front or on screen: a question whether the user trusts the folder that waited
    /// for the window shows, the Software Factory's tabs and the CI logs that left out a change while out of view catch
    /// up on it, the terminals now in view lose their red dot and a focused AI composer offers the editor's selection.
    pub(crate) fn came_forward(&self) {
        crate::window::folder::ask_waiting_trust(self.controller);
        ide_ui_factory::came_to_front(self.controller.handle(), self.controller.context().factory_ui());
        ide_ui_ci::came_to_front(self.controller.context().ci(), self.controller.handle());
        self.controller
            .context()
            .beyond()
            .terminals
            .came_to_front(self.controller);
        ide_ui_agent::came_to_front(self.controller.context().agent(), self.controller);
        crate::server_agents::came_to_front(&**self.controller.context());
    }

    /// A window tab came on screen or left it: one on screen beside the tab in front shows a picture of the sidebar.
    pub(in crate::window) fn visibility_changed(&self, tab: &Rc<TabWindow>) {
        if self.controller.restoring().is_restoring() {
            return;
        }
        let current = self.current();
        if current.is_some_and(|current| Rc::ptr_eq(&current, tab)) || tab.has_picture() {
            return;
        }
        let visible = tab
            .window()
            .occlusionState()
            .contains(objc2_app_kit::NSWindowOcclusionState::Visible);
        if visible {
            self.controller.sidebar().picture_sidebar_in(tab);
        }
    }

    /// Lists only the tab in front of each tab group in the Window menu and the Dock's menu, so a folder appears once
    /// there however many tabs it has; a tab dragged out into a window of its own stays listed.
    pub(in crate::window) fn list_fronts(&self) {
        if self.controller.workspace().is_away() {
            for tab in &self.all() {
                tab.window().setExcludedFromWindowsMenu(true);
            }
            return;
        }
        let current = self.current().map(|current| Retained::as_ptr(&current.window()));
        // Each group's size and the window in front of it, asked of AppKit once per group.
        let mut fronts: HashMap<*const NSWindowTabGroup, (usize, Option<*const NSWindow>)> = HashMap::new();
        for tab in &self.all() {
            // Asking a window without a group for its group makes one, which lays the whole window out anew.
            let grouped = tab.window().tabbedWindows().is_some();
            let hidden = grouped
                && tab.window().tabGroup().is_some_and(|group| {
                    let (count, front) = *fronts.entry(Retained::as_ptr(&group)).or_insert_with(|| {
                        let windows = group.windows();
                        let front = current
                            .filter(|current| windows.iter().any(|w| Retained::as_ptr(&w) == *current))
                            .or_else(|| group.selectedWindow().map(|w| Retained::as_ptr(&w)));
                        (windows.len(), front)
                    });
                    count > 1 && front.is_some_and(|front| front != Retained::as_ptr(&tab.window()))
                });
            // Each change has AppKit rebuild the Window menu's items, though a tab switch mostly changes two windows.
            if tab.window().isExcludedFromWindowsMenu() != hidden {
                tab.window().setExcludedFromWindowsMenu(hidden);
            }
        }
    }

    /// Whether the window has one tab left, whose closing closes the window.
    pub(in crate::window) fn is_last(&self) -> bool {
        self.state.open.count() <= 1
    }

    /// The tab that comes to the front when `tab` closes, as AppKit picks it: the next one in its tab bar, else the one
    /// before.
    pub(super) fn neighbour(&self, tab: &TabWindow) -> Option<Rc<TabWindow>> {
        let windows: Vec<Retained<NSWindow>> = tab.window().tabbedWindows()?.iter().collect();
        let at = windows.iter().position(|w| std::ptr::eq(&**w, &*tab.window()))?;
        let next = windows.get(order::neighbour(at, windows.len())?)?;
        self.of_window(next)
    }
}
