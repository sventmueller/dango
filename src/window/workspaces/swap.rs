//! Swapping the workspace that shows: the tab group of one comes back out of sight at the other's place and comes
//! forward whole, then the other leaves the screen with its windows out of their tab group, as Tapa's frames do.

use std::rc::Rc;

use objc2::DefinedClass;
use objc2::rc::Retained;
use objc2_app_kit::{NSWindow, NSWindowAnimationBehavior, NSWindowOrderingMode, NSWindowTabbingMode};
use objc2_foundation::NSRect;

use crate::window::sidebar::first_shown;
use crate::window::tabs::TabWindow;
use crate::window::{Panel, WindowController, activity_bar};

/// What a workspace off screen kept to come back as it was.
pub(in crate::window) struct Away {
    /// The tabs of the tab group that showed, in the order of its tab bar.
    tabs: Vec<Rc<TabWindow>>,
    /// The tab that was in front.
    front: Rc<TabWindow>,
    /// The tabs dragged out into windows of their own, with where they were.
    apart: Vec<(Rc<TabWindow>, NSRect)>,
}

impl Away {
    /// Every tab it kept, the tab group's in their order first.
    pub(in crate::window) fn tabs(&self) -> Vec<Rc<TabWindow>> {
        let apart = self.apart.iter().map(|(tab, _)| tab.clone());
        self.tabs.iter().cloned().chain(apart).collect()
    }
}

/// How the sidebar of the workspace that showed looked, which the one taking its place takes on.
pub(in crate::window) struct Look {
    panel: Option<Panel>,
    open: bool,
    width: f64,
    collapsed: bool,
}

impl Look {
    fn of(controller: &WindowController) -> Look {
        if let Some(tab) = controller.current_tab() {
            controller.remember_sidebar_width(&tab);
        }
        Look {
            panel: controller.picked_panel(),
            open: controller.panel_open(),
            width: controller.panel_width(),
            collapsed: controller.current_tab().is_some_and(|tab| tab.sidebar_collapsed()),
        }
    }
}

/// Shows `target` in place of `shown`, which leaves the screen.
pub(super) fn swap(shown: &WindowController, target: &WindowController) {
    let Some(window) = shown.window() else { return };
    let look = Look::of(shown);
    target.come_back_at(window.frame(), Some(&window), Some(&look));
    shown.take_away();
}

impl WindowController {
    /// Takes the window off screen with every tab, keeping their order for when it shows again.
    pub(in crate::window) fn take_away(&self) {
        if self.is_away() {
            return;
        }
        let tabs = self.ordered_tabs();
        let Some(front) = self.current_tab().or_else(|| tabs.first().cloned()) else {
            return;
        };
        self.remember_sidebar_width(&front);
        let grouped: Vec<Retained<NSWindow>> = front
            .window
            .tabbedWindows()
            .map(|tabbed| tabbed.iter().collect())
            .unwrap_or_else(|| vec![front.window.clone()]);
        let (together, apart): (Vec<Rc<TabWindow>>, Vec<Rc<TabWindow>>) = tabs
            .iter()
            .cloned()
            .partition(|tab| grouped.iter().any(|window| std::ptr::eq(&**window, &*tab.window)));
        let apart = apart
            .into_iter()
            .map(|tab| {
                let frame = tab.window.frame();
                (tab, frame)
            })
            .collect();
        *self.ivars().workspace.away.borrow_mut() = Some(Away {
            tabs: together,
            front,
            apart,
        });
        still(|| {
            for tab in &tabs {
                hide(&tab.window);
            }
        });
    }

    /// Brings the window back from off screen, or shows it for the first time, at `place` behind `below` if given,
    /// with the sidebar as `look` has it, and makes it key.
    pub(in crate::window) fn come_back_at(&self, place: NSRect, below: Option<&NSWindow>, look: Option<&Look>) {
        let Some(front) = self.bring_back(place, below) else {
            return;
        };
        if let Some(look) = look {
            self.take_look(look);
        }
        front.window.makeKeyAndOrderFront(None);
        self.make_current(&front);
        let collapsed = look.map_or_else(|| front.sidebar_collapsed(), |look| look.collapsed);
        self.fit_sidebar(&front, collapsed);
        self.sync_tab_bar(&front);
        self.list_front_tabs();
    }

    /// Groups the window's tabs anew in their order out of sight at `place`, the one in front ordered in behind
    /// `below`, else in front; the tab in front.
    fn bring_back(&self, place: NSRect, below: Option<&NSWindow>) -> Option<Rc<TabWindow>> {
        let away = self.ivars().workspace.away.borrow_mut().take();
        let open = self.open_tabs();
        let (mut together, front, mut apart) = match away {
            // A tab selected while away comes back in front.
            Some(away) => (away.tabs, self.current_tab().or(Some(away.front)), away.apart),
            None => (self.ordered_tabs(), self.current_tab(), Vec::new()),
        };
        let is_open = |tab: &Rc<TabWindow>| open.iter().any(|own| Rc::ptr_eq(own, tab));
        together.retain(is_open);
        apart.retain(|(tab, _)| is_open(tab));
        // A tab that opened while the workspace was away goes to the end of its tab bar.
        for tab in &open {
            let known = together
                .iter()
                .chain(apart.iter().map(|(tab, _)| tab))
                .any(|own| Rc::ptr_eq(own, tab));
            if !known {
                together.push(tab.clone());
            }
        }
        let front = front
            .filter(|front| is_open(front))
            .or_else(|| together.first().cloned())?;
        let index = together.iter().position(|tab| Rc::ptr_eq(tab, &front)).unwrap_or(0);
        self.ivars().documents.later.moved_to_place(place);
        for tab in &together {
            if tab.window.frame() != place {
                tab.window.setFrame_display(place, false);
            }
            tab.window.setExcludedFromWindowsMenu(false);
        }
        let animations: Vec<NSWindowAnimationBehavior> =
            together.iter().map(|tab| tab.window.animationBehavior()).collect();
        for tab in &together {
            tab.window.setAnimationBehavior(NSWindowAnimationBehavior::None);
        }
        still(|| {
            // Grouped before any of them shows, the tab bar has its tabs in place as the group comes forward.
            for before in &together[..index] {
                front
                    .window
                    .addTabbedWindow_ordered(&before.window, NSWindowOrderingMode::Below);
            }
            let mut last = front.window.clone();
            for after in together.iter().skip(index + 1) {
                last.addTabbedWindow_ordered(&after.window, NSWindowOrderingMode::Above);
                last = after.window.clone();
            }
            if let Some(group) = front.window.tabGroup() {
                group.setSelectedWindow(Some(&front.window));
            }
            // AppKit would add a window ordered in as a tab to a shown window of its tabbing identifier.
            let mode = front.window.tabbingMode();
            front.window.setTabbingMode(NSWindowTabbingMode::Disallowed);
            match below {
                Some(below) => front
                    .window
                    .orderWindow_relativeTo(NSWindowOrderingMode::Below, below.windowNumber()),
                None => front.window.orderFront(None),
            }
            front.window.setTabbingMode(mode);
        });
        for (tab, animation) in together.iter().zip(animations) {
            tab.window.setAnimationBehavior(animation);
        }
        for (tab, frame) in apart {
            tab.window.setFrame_display(frame, false);
            tab.window.setExcludedFromWindowsMenu(false);
            tab.window
                .orderWindow_relativeTo(NSWindowOrderingMode::Below, front.window.windowNumber());
        }
        Some(front)
    }

    /// Takes on the sidebar of the workspace whose place the window takes: its panel, open or closed, and its width.
    fn take_look(&self, look: &Look) {
        self.set_saved_panel_width(super::super::sidebar::activity_width() + look.width);
        if let Some(panel) = look.panel {
            self.show_panel(first_shown(panel, &activity_bar::hidden()));
        }
        if self.panel_open() != look.open {
            self.set_panel_open(look.open);
        }
    }
}

/// Takes `window` off screen and out of its tab group, without the fade over the window that takes its place.
fn hide(window: &NSWindow) {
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

/// Runs `change` with implicit animations off, so windows that group and order in do not slide or grow.
fn still(change: impl FnOnce()) {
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
