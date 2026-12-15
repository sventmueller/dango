//! A switch in full screen (E202): macOS lets no other window into a full-screen Space, so the windows in the Space
//! stay and the tabs of the workspace that comes move into them with their live views, while the tabs of the one that
//! goes move into windows off screen.

use std::rc::Rc;

use ide_ui_workspaces::swap::{hide, still};
use objc2::DefinedClass;
use objc2::rc::Retained;
use objc2_app_kit::{NSWindow, NSWindowOrderingMode};

use super::swap::{Coming, Look, comes_forward, coming, keep_away};
use crate::window::WindowController;
use crate::window::tabs::TabWindow;
use crate::window::tabs::shell::{discard, trade};

/// The windows of `shown`'s tab group in the Space, in the order of its tab bar.
fn shells(shown: &WindowController) -> Vec<Retained<NSWindow>> {
    let Some(front) = shown.current_tab() else {
        return Vec::new();
    };
    front
        .window()
        .tabbedWindows()
        .map(|tabbed| tabbed.iter().collect())
        .unwrap_or_else(|| vec![front.window()])
}

/// Whether a sheet hangs on a window of `shown`'s tab group, which cannot go with its tab into another window.
pub(super) fn blocked(shown: &WindowController) -> bool {
    shells(shown).iter().any(|window| window.attachedSheet().is_some())
}

/// Shows `target` in the windows of `shown`, which fills its screen in a Space of its own, and takes `shown` off
/// screen.
pub(super) fn exchange(shown: &WindowController, target: &WindowController) {
    super::swap::loosen(target);
    let shells = shells(shown);
    let Some(first) = shells.first().cloned() else { return };
    let look = Look::of(shown);
    let leaving: Vec<Rc<TabWindow>> = shells.iter().filter_map(|window| shown.tab_of_window(window)).collect();
    let tabs = keep_away(shown);
    target.ivars().documents.later.moved_to_place(first.frame());
    let Some(Coming { together, front, apart }) = coming(target) else {
        return;
    };
    still(|| {
        for tab in tabs
            .iter()
            .filter(|tab| !leaving.iter().any(|own| Rc::ptr_eq(own, tab)))
        {
            hide(&tab.window());
        }
        let mut last = first.clone();
        let mut emptied = Vec::new();
        for (index, shell) in shells.iter().enumerate() {
            let own = leaving.iter().find(|tab| std::ptr::eq(&*tab.window(), &**shell));
            match (own, together.get(index)) {
                (Some(own), Some(coming)) => trade(own, coming),
                (Some(own), None) => {
                    let spare = crate::window::tabs::shell::window(shown, &shown.tabbing_identifier(), shell.frame());
                    own.move_to(&spare);
                    hide(&spare);
                    emptied.push(shell.clone());
                    continue;
                }
                _ => {}
            }
            last = shell.clone();
        }
        for coming in together.iter().skip(shells.len()) {
            let old = coming.window();
            let fresh = crate::window::tabs::shell::window(target, &target.tabbing_identifier(), first.frame());
            coming.move_to(&fresh);
            discard(&old);
            last.addTabbedWindow_ordered(&fresh, NSWindowOrderingMode::Above);
            last = fresh;
        }
        for (tab, frame) in apart {
            tab.window().setFrame_display(frame, false);
            tab.window().setExcludedFromWindowsMenu(false);
            tab.window().orderFront(None);
        }
        if let Some(group) = front.window().tabGroup() {
            group.setSelectedWindow(Some(&front.window()));
        }
        // Only once another tab is selected does an emptied window close as a tab, not as a Space of its own.
        for shell in &emptied {
            discard(shell);
        }
    });
    comes_forward(target, &front, Some(&look), true);
    // The window stays key, so nothing tells the toolbar in full screen to clear the sidebar's column again.
    front.clear_above_sidebar(true);
    target.sidebar().follow_toolbar();
}
