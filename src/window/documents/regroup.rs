//! Grouping a window's tabs anew out of sight, where AppKit's own moves leave the tab bar out of step with the windows
//! of its group: clicks on the bar then land on the tab beside the one they show, and "Merge All Windows" leaves tabs
//! behind.

use objc2::MainThreadOnly;
use std::rc::Rc;

use ide_ui_workspaces::swap::{hide, still};
use objc2::rc::Retained;
use objc2_app_kit::{NSWindow, NSWindowOrderingMode};

use crate::window::tabs::TabWindow;
use crate::window::{TabId, WindowController};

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

/// Groups the tabs of `controller`'s window anew where they stand, so that its tab bar shows each of them.
pub(in crate::window) fn regroup_tabs(controller: &WindowController) {
    if controller.workspace().is_away() || controller.workspace().in_full_screen() {
        return;
    }
    let Some(front) = controller.current_tab() else { return };
    let Some(group) = front.window().tabGroup() else { return };
    let windows: Vec<Retained<NSWindow>> = group.windows().iter().collect();
    regroup_around(&front.window(), &windows);
    reshow_titles(controller);
    controller.list_front_tabs();
}

/// Gives each tab of `controller` its title again, as a tab draws the icon of its attributed title only when it gets
/// the title in its tab group, which a tab grouped anew left.
pub(in crate::window) fn reshow_titles(controller: &WindowController) {
    for tab in controller.open_tabs() {
        let title = tab.shown_title();
        if !title.is_empty() {
            tab.show_title(&title);
        }
    }
}

/// The tabs of `controller`'s workspace in windows of their own beside the tab group in front, as a tab moved to a new
/// window leaves them.
pub(in crate::window) fn tabs_apart(controller: &WindowController) -> Vec<Rc<TabWindow>> {
    let Some(front) = controller.current_tab() else {
        return Vec::new();
    };
    let grouped: Vec<Retained<NSWindow>> = front
        .window()
        .tabbedWindows()
        .map_or_else(|| vec![front.window().clone()], |tabbed| tabbed.iter().collect());
    controller
        .ordered_tabs()
        .into_iter()
        .filter(|tab| !grouped.iter().any(|window| std::ptr::eq(&**window, &*tab.window())))
        .collect()
}

/// Brings every tab of `controller`'s workspace into the tab group in front, the others after its own in their order,
/// in place of AppKit's "Merge All Windows".
pub(in crate::window) fn merge_tabs(controller: &WindowController) {
    let apart = tabs_apart(controller);
    let Some(front) = controller.current_tab() else { return };
    if apart.is_empty() || controller.workspace().in_full_screen() {
        return;
    }
    let mut windows: Vec<Retained<NSWindow>> = front
        .window()
        .tabbedWindows()
        .map_or_else(|| vec![front.window().clone()], |tabbed| tabbed.iter().collect());
    windows.extend(apart.iter().map(|tab| tab.window().clone()));
    regroup_around(&front.window(), &windows);
    reshow_titles(controller);
    controller.list_front_tabs();
    crate::session::changed();
}

/// Puts the documents `ids`, each alone in a window tab of the same tab bar, into the places among them the tab
/// bar gives in that order, as the server orders a workspace's tabs (docs/phase-30.md, E439); whether they are in that
/// order now. Documents in panes, or a workspace off screen or in full screen, keep their places.
pub(crate) fn order_documents(controller: &WindowController, ids: &[TabId]) -> bool {
    let workspace = controller.workspace();
    if workspace.is_away() || workspace.in_full_screen() {
        return false;
    }
    let tabs: Option<Vec<Rc<TabWindow>>> = ids.iter().map(|id| controller.tab_of_document(*id)).collect();
    let Some(tabs) = tabs.filter(|tabs| tabs.iter().all(|tab| tab.documents().len() == 1)) else {
        return false;
    };
    let Some(front) = controller.current_tab() else {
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
    let mut places = current.clone();
    places.sort_unstable();
    if places == current {
        return true;
    }
    for (tab, at) in tabs.iter().zip(places) {
        if let Some(slot) = windows.get_mut(at) {
            *slot = tab.window();
        }
    }
    // `insertWindow:atIndex:` moves a window within its group but leaves its tab where it was in the bar, and can leave
    // a second window of the group on screen.
    regroup_around(&front.window(), &windows);
    reshow_titles(controller);
    controller.list_front_tabs();
    crate::session::changed();
    true
}
