//! Swapping the workspace that shows: the tab group of one comes back out of sight at the other's place and comes
//! forward whole, then the other leaves the screen with its windows out of their tab group. Both kinds of window,
//! a sidebar's and a folder window's, swap their workspaces' native tab groups this way.

use objc2::rc::Retained;
use objc2_app_kit::{NSWindow, NSWindowAnimationBehavior, NSWindowOrderingMode, NSWindowTabbingMode};
use objc2_foundation::NSRect;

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

/// Runs `change` with implicit animations off, so that windows that group and order in neither slide nor grow; the run
/// loop presents the final group.
pub fn still(change: impl FnOnce()) {
    objc2_quartz_core::CATransaction::begin();
    objc2_quartz_core::CATransaction::setDisableActions(true);
    objc2_app_kit::NSAnimationContext::beginGrouping();
    let context = objc2_app_kit::NSAnimationContext::currentContext();
    context.setDuration(0.0);
    context.setAllowsImplicitAnimation(false);
    change();
    objc2_app_kit::NSAnimationContext::endGrouping();
    objc2_quartz_core::CATransaction::commit();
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
/// there, and a window ordered in would grow from a smaller size as a new document window does.
pub fn regroup(
    shown: &NSWindow,
    before: &[Retained<NSWindow>],
    after: &[Retained<NSWindow>],
    below: Option<&NSWindow>,
    inside: impl FnOnce(),
) {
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
    let animations: Vec<NSWindowAnimationBehavior> = windows.iter().map(|window| window.animationBehavior()).collect();
    for window in &windows {
        window.setAnimationBehavior(NSWindowAnimationBehavior::None);
    }
    still(|| {
        // AppKit's tab bar keeps a window added again to its group at its old place while the group moves it, so clicks
        // on the bar would land on its neighbour.
        // A window can point at a group that lists it no more; emptying that group would free it under the window.
        if let Some(group) = shown.tabGroup()
            && group.windows().iter().any(|member| std::ptr::eq(&*member, shown))
        {
            for window in before.iter().chain(after) {
                if window.tabGroup().is_some_and(|theirs| std::ptr::eq(&*theirs, &*group)) {
                    group.removeWindow(window);
                }
            }
        }
        for window in before {
            shown.addTabbedWindow_ordered(window, NSWindowOrderingMode::Below);
        }
        let mut last: &NSWindow = shown;
        for window in after {
            last.addTabbedWindow_ordered(window, NSWindowOrderingMode::Above);
            last = window;
        }
        if let Some(group) = shown.tabGroup() {
            group.setSelectedWindow(Some(shown));
        }
        // AppKit would add a window ordered in as a tab to a shown window of its tabbing identifier, such as the rest
        // of a workspace one of its tabs was moved out of.
        let mode = shown.tabbingMode();
        shown.setTabbingMode(NSWindowTabbingMode::Disallowed);
        match below {
            Some(below) => shown.orderWindow_relativeTo(NSWindowOrderingMode::Below, below.windowNumber()),
            None => shown.orderFront(None),
        }
        shown.setTabbingMode(mode);
        inside();
    });
    for (window, animation) in windows.iter().zip(animations) {
        window.setAnimationBehavior(animation);
    }
}
