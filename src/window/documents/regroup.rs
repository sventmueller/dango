//! Grouping a window's tabs anew out of sight, where AppKit's own moves leave the tab bar out of step with the windows
//! of its group: clicks on the bar then land on the tab beside the one they show, and "Merge All Windows" leaves tabs
//! behind.

use std::rc::Rc;

use ide_ui_workspaces::swap::{hide, still};
use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::{NSWindow, NSWindowOrderingMode};

use super::{Tabs, order};
use crate::window::TabId;
use crate::window::tabs::TabWindow;

/// Groups `windows` anew out of sight as the tabs of `front`'s group, in their order, `front` staying in front.
fn regroup_around(front: &NSWindow, windows: &[Retained<NSWindow>]) {
    let Some(at) = windows.iter().position(|window| std::ptr::eq(&**window, front)) else {
        return;
    };
    let (before, after) = (&windows[..at], &windows[at + 1..]);
    if before.is_empty() && after.is_empty() {
        return;
    }
    let above = front.isVisible().then(|| directly_above(front));
    still(|| {
        // AppKit's tab bar keeps the item of a window that left it while the bar still animates, and raises on getting
        // the window again; out of its group first, `front` starts one with a new bar.
        let key = front.isKeyWindow();
        if let Some(group) = front.tabGroup()
            && group.windows().len() > 1
        {
            group.removeWindow(front);
        }
        for window in before.iter().chain(after) {
            hide(window);
        }
        for window in before {
            front.addTabbedWindow_ordered(window, NSWindowOrderingMode::Below);
        }
        let mut last = front;
        for window in after {
            last.addTabbedWindow_ordered(window, NSWindowOrderingMode::Above);
            last = window;
        }
        if let Some(group) = front.tabGroup() {
            group.setSelectedWindow(Some(front));
        }
        // When several windows of the group were still on screen, the window server drops `front` too, which AppKit goes
        // on calling visible.
        match above {
            Some(Some(above)) => front.orderWindow_relativeTo(NSWindowOrderingMode::Below, above.windowNumber()),
            Some(None) => front.orderFront(None),
            None => {}
        }
        if key && !front.isKeyWindow() {
            front.makeKeyWindow();
        }
    });
}

/// The app's window right above `front` on screen, if it is not the topmost.
fn directly_above(front: &NSWindow) -> Option<Retained<NSWindow>> {
    let ordered = objc2_app_kit::NSApplication::sharedApplication(front.mtm()).orderedWindows();
    let at = ordered.iter().position(|window| std::ptr::eq(&*window, front))?;
    let grouped = front.tabbedWindows();
    (ordered.iter().take(at).collect::<Vec<_>>().into_iter().rev()).find(|window| {
        window.isVisible()
            && !(grouped.as_ref()).is_some_and(|tabs| tabs.iter().any(|tab| std::ptr::eq(&*tab, &**window)))
    })
}

/// The windows of `front`'s tab group in the order of its tab bar, `front` alone without one.
fn grouped_with(front: &TabWindow) -> Vec<Retained<NSWindow>> {
    front
        .window()
        .tabbedWindows()
        .map_or_else(|| vec![front.window()], |tabbed| tabbed.iter().collect())
}

impl Tabs<'_> {
    /// Groups the tabs anew where they stand, so that the tab bar shows each of them.
    pub(in crate::window) fn regroup(&self) {
        if self.stand_still() {
            return;
        }
        let Some(front) = self.current() else { return };
        let Some(group) = front.window().tabGroup() else { return };
        let windows: Vec<Retained<NSWindow>> = group.windows().iter().collect();
        self.regroup_as(&front, &windows);
    }

    /// Whether AppKit must leave the tabs grouped as they are: off screen, or in a Space of their own.
    fn stand_still(&self) -> bool {
        let workspace = self.controller.workspace();
        workspace.is_away() || workspace.in_full_screen()
    }

    fn regroup_as(&self, front: &TabWindow, windows: &[Retained<NSWindow>]) {
        regroup_around(&front.window(), windows);
        self.reshow_titles();
        self.list_fronts();
    }

    /// Gives each tab its title again, as a tab draws the icon of its attributed title only when it gets the title in
    /// its tab group, which a tab grouped anew left.
    pub(in crate::window) fn reshow_titles(&self) {
        for tab in self.all() {
            let title = tab.shown_title();
            if !title.is_empty() {
                tab.show_title(&title);
            }
        }
    }

    /// The tabs in windows of their own beside the tab group in front, as a tab moved to a new window leaves them.
    pub(in crate::window) fn apart(&self) -> Vec<Rc<TabWindow>> {
        let Some(front) = self.current() else {
            return Vec::new();
        };
        let grouped = grouped_with(&front);
        self.ordered()
            .into_iter()
            .filter(|tab| !grouped.iter().any(|window| std::ptr::eq(&**window, &*tab.window())))
            .collect()
    }

    /// Brings every tab into the tab group in front, the others after its own in their order, in place of AppKit's
    /// "Merge All Windows".
    pub(in crate::window) fn merge(&self) {
        let apart = self.apart();
        let Some(front) = self.current() else { return };
        if apart.is_empty() || self.controller.workspace().in_full_screen() {
            return;
        }
        let mut windows = grouped_with(&front);
        windows.extend(apart.iter().map(|tab| tab.window()));
        self.regroup_as(&front, &windows);
        crate::window::record::changed();
    }

    /// Puts the documents `ids`, each alone in a window tab of the same tab bar, into the places among them the tab
    /// bar gives in that order, as the server orders a workspace's tabs; whether they are in that order now. Documents
    /// in panes, or a workspace off screen or in full screen, keep their places.
    pub(crate) fn put_in_order(&self, ids: &[TabId]) -> bool {
        if self.stand_still() {
            return false;
        }
        let tabs: Option<Vec<Rc<TabWindow>>> = ids.iter().map(|id| self.holding(*id)).collect();
        let Some(tabs) = tabs.filter(|tabs| tabs.iter().all(|tab| tab.documents().len() == 1)) else {
            return false;
        };
        let Some(front) = self.current() else {
            return false;
        };
        let Some(tabbed) = front.window().tabbedWindows() else {
            return tabs.len() < 2;
        };
        let mut windows: Vec<Retained<NSWindow>> = tabbed.iter().collect();
        let place = |tab: &Rc<TabWindow>| windows.iter().position(|w| std::ptr::eq(&**w, &*tab.window()));
        let Some(current) = tabs.iter().map(place).collect::<Option<Vec<usize>>>() else {
            return false;
        };
        let Some(places) = order::sorted_places(&current) else {
            return true;
        };
        for (tab, at) in tabs.iter().zip(places) {
            if let Some(slot) = windows.get_mut(at) {
                *slot = tab.window();
            }
        }
        // `insertWindow:atIndex:` moves a window within its group but leaves its tab where it was in the bar, and can
        // leave a second window of the group on screen.
        self.regroup_as(&front, &windows);
        crate::window::record::changed();
        true
    }
}
