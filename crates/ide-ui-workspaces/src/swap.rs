//! Swapping the workspace that shows: the tab group of one comes back out of sight at the other's place and comes
//! forward whole, then the other leaves the screen with its windows out of their tab group. Both kinds of window,
//! a sidebar's and a folder window's, swap their workspaces' native tab groups this way.

use objc2::rc::Retained;
use objc2_app_kit::{NSWindow, NSWindowAnimationBehavior, NSWindowOrderingMode, NSWindowTabbingMode};
use objc2_foundation::{NSObjectProtocol, NSRect};

/// Takes `window` off screen and out of its tab group, without the fade over the window that takes its place, and out
/// of the Window menu.
pub fn hide(window: &NSWindow) {
    if let Some(group) = window.tabGroup()
        && group.windows().len() > 1
    {
        group.removeWindow(window);
    }
    let animation = window.animationBehavior();
    window.setAnimationBehavior(NSWindowAnimationBehavior::None);
    window.orderOut(None);
    window.setAnimationBehavior(animation);
    window.setExcludedFromWindowsMenu(true);
}

/// Takes `window`, the selected tab of its tab group, off screen with the group kept whole, so that it comes back without
/// being grouped anew; whether AppKit can, else nothing changed and the caller hides the group's windows one by one.
pub fn set_aside(window: &NSWindow) -> bool {
    // AppKit dissolves the tab group of a window ordered out unless this private flag is set; without it the group is
    // built anew on every switch, tab by tab.
    let ignore = objc2::sel!(_setIgnoreWindowStackController:);
    if !window.respondsToSelector(ignore) {
        return false;
    }
    let animation = window.animationBehavior();
    window.setAnimationBehavior(NSWindowAnimationBehavior::None);
    // SAFETY: the window answers the selector, which takes one BOOL and returns nothing.
    unsafe { objc2::msg_send![window, _setIgnoreWindowStackController: true] }
    window.orderOut(None);
    // SAFETY: as above.
    unsafe { objc2::msg_send![window, _setIgnoreWindowStackController: false] }
    window.setAnimationBehavior(animation);
    window.setExcludedFromWindowsMenu(true);
    true
}

/// Runs `change` with implicit animations off, so that windows that group and order in neither slide nor grow; the run
/// loop presents the final group.
pub fn still(change: impl FnOnce()) {
    objc2_quartz_core::CATransaction::begin();
    objc2_quartz_core::CATransaction::setDisableActions(true);
    objc2_app_kit::NSAnimationContext::beginGrouping();
    let _closed = Closed;
    let context = objc2_app_kit::NSAnimationContext::currentContext();
    context.setDuration(0.0);
    context.setAllowsImplicitAnimation(false);
    change();
}

/// Closes what `still` opened, also when an AppKit exception, a panic under `catch-all`, unwinds out of the change: a
/// transaction left open stops the app from drawing and has AppKit refuse every modal alert.
struct Closed;

impl Drop for Closed {
    fn drop(&mut self) {
        objc2_app_kit::NSAnimationContext::endGrouping();
        objc2_quartz_core::CATransaction::commit();
    }
}

/// Moves each of `windows`, off screen, to `place` and back into the Window menu.
pub fn place(windows: &[Retained<NSWindow>], place: Option<NSRect>) {
    for window in windows {
        if let Some(place) = place
            && window.frame() != place
        {
            window.setFrame_display(place, false);
        }
        window.setExcludedFromWindowsMenu(false);
    }
}

/// Groups `shown` with `before` and `after` in their order out of sight and orders the group in behind `below`, else in
/// front, `shown` its selected tab; `inside` runs within, as the group is complete and not drawn yet. Grouped before any
/// of them shows, the tab bar has its tabs in place as the group comes forward; grouped on screen, it would slide them
/// there, and a window ordered in would grow from a smaller size as a new document window does. A group still whole
/// in that order is only ordered in; whether it was grouped anew.
pub fn regroup(
    shown: &NSWindow,
    before: &[Retained<NSWindow>],
    after: &[Retained<NSWindow>],
    below: Option<&NSWindow>,
    inside: impl FnOnce(),
) -> bool {
    let others = |windows: &[Retained<NSWindow>]| -> Vec<Retained<NSWindow>> {
        windows
            .iter()
            .filter(|window| !std::ptr::eq(&***window, shown))
            .cloned()
            .collect()
    };
    let (before, after) = (&others(before)[..], &others(after)[..]);
    let windows: Vec<&NSWindow> = before
        .iter()
        .map(|window| &**window)
        .chain(std::iter::once(shown))
        .chain(after.iter().map(|window| &**window))
        .collect();
    let whole = shown.tabbedWindows().is_some_and(|tabbed| {
        tabbed.len() == windows.len()
            && tabbed
                .iter()
                .zip(&windows)
                .all(|(member, window)| std::ptr::eq(&*member, *window))
    });
    let animations: Vec<NSWindowAnimationBehavior> = windows.iter().map(|window| window.animationBehavior()).collect();
    for window in &windows {
        window.setAnimationBehavior(NSWindowAnimationBehavior::None);
    }
    still(|| {
        // AppKit's tab bar keeps a window added again to its group at its old place while the group moves it, so clicks
        // on the bar would land on its neighbour.
        // A window can point at a group that lists it no more; emptying that group would free it under the window.
        // Asking a window without a group for its group makes one, which lays the whole window out anew.
        if !whole
            && let Some(tabbed) = shown.tabbedWindows()
            && tabbed.iter().any(|member| std::ptr::eq(&*member, shown))
            && let Some(group) = shown.tabGroup()
        {
            for window in before.iter().chain(after) {
                if tabbed.iter().any(|member| std::ptr::eq(&*member, &**window)) {
                    group.removeWindow(window);
                }
            }
        }
        if !whole {
            for window in before {
                shown.addTabbedWindow_ordered(window, NSWindowOrderingMode::Below);
            }
            let mut last: &NSWindow = shown;
            for window in after {
                last.addTabbedWindow_ordered(window, NSWindowOrderingMode::Above);
                last = window;
            }
        }
        if (!before.is_empty() || !after.is_empty())
            && let Some(group) = shown.tabGroup()
            && !group
                .selectedWindow()
                .is_some_and(|selected| std::ptr::eq(&*selected, shown))
        {
            group.setSelectedWindow(Some(shown));
        }
        // AppKit would add a window ordered in as a tab to a shown window of its tabbing identifier, such as the rest
        // of a workspace one of its tabs was moved out of.
        {
            let _restored = Tabbing(shown, shown.tabbingMode());
            shown.setTabbingMode(NSWindowTabbingMode::Disallowed);
            match below {
                Some(below) => shown.orderWindow_relativeTo(NSWindowOrderingMode::Below, below.windowNumber()),
                None => shown.orderFront(None),
            }
        }
        inside();
    });
    for (window, animation) in windows.iter().zip(animations) {
        window.setAnimationBehavior(animation);
    }
    !whole
}

/// Gives the window back its tabbing mode, also when ordering it in unwinds; left disallowed, it never groups again.
struct Tabbing<'a>(&'a NSWindow, NSWindowTabbingMode);

impl Drop for Tabbing<'_> {
    fn drop(&mut self) {
        self.0.setTabbingMode(self.1);
    }
}
