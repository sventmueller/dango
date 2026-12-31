//! Swapping the workspace that shows: the tab group of one comes back out of sight at the other's place and comes
//! forward whole, then the other leaves the screen with its windows out of their tab group; the windows move as
//! `ide_ui_workspaces::swap` moves Tapa's.

use std::path::PathBuf;
use std::rc::Rc;

use ide_ui_workspaces::swap::{hide, place as place_all, regroup, set_aside, still};
use ide_window_model::order;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSView, NSWindow, NSWindowOrderingMode};
use objc2_foundation::NSRect;

use super::Workspace;
use crate::window::AppContext;
use crate::window::documents::Order;
use crate::window::sidebar::first_shown;
use crate::window::tabs::TabWindow;
use crate::window::{Panel, WindowController, activity_bar};

/// Opens a window of `folder` with the tabs of its layout and those `fill` opens behind the others, without the focus.
/// The tabs open out of sight, as AppKit orders a window in as soon as another joins its tab group, and once the
/// folder is read; `fill` is dropped when the window closes before that.
pub(crate) fn open_behind(
    cx: &Rc<AppContext>,
    mtm: MainThreadMarker,
    folder: PathBuf,
    fill: impl FnOnce(&WindowController) + 'static,
) {
    let controller = WindowController::open_hidden(cx, mtm, Some(folder));
    let Some(place) = controller.window().map(|window| window.frame()) else {
        return;
    };
    crate::window::folder::ask_trust_once_key(&controller);
    controller.workspace().take_away();
    controller.folder().when_ready(move |controller| {
        controller.restoring().open_layout();
        controller.restoring().finish();
        controller.restoring().cancel();
        fill(controller);
        // The user may have come to the window before its folder was read.
        if controller.workspace().is_away() {
            show_behind(controller, place);
        }
    });
}

/// Shows the window of `controller`, off screen, at `place` behind the one in front.
fn show_behind(controller: &WindowController, place: NSRect) {
    let front = crate::window::frontmost_in(controller.context(), controller.mtm())
        .filter(|front| front.id() != controller.id() && front.workspace().is_on_screen())
        .filter(|front| !front.workspace().in_full_screen())
        .and_then(|front| front.window());
    let Some((tab, _)) = controller.workspace().bring_back(place, front.as_deref()) else {
        return;
    };
    tab.window().orderBack(None);
    controller.tabs().reshow_titles();
    controller.tabs().make_current(&tab);
    controller.sidebar().fit(&tab, tab.sidebar_collapsed());
    controller.tabs().sync_tab_bar(&tab);
    controller.tabs().list_fronts();
    controller.folder().attach_in_front();
}

/// What a workspace off screen kept to come back as it was.
pub(super) struct Away {
    /// The tabs of the tab group that showed, in the order of its tab bar.
    tabs: Vec<Rc<TabWindow>>,
    front: Rc<TabWindow>,
    /// The tabs dragged out into windows of their own, with where they were.
    apart: Vec<(Rc<TabWindow>, NSRect)>,
}

/// How the sidebar of the workspace that showed looked, which the one taking its place takes on.
pub(super) struct Look {
    panel: Option<Panel>,
    overview: Option<Retained<NSView>>,
    open: bool,
    width: f64,
    collapsed: bool,
}

impl Look {
    pub(super) fn of(controller: &WindowController) -> Look {
        if let Some(tab) = controller.tabs().current() {
            controller.sidebar().remember_width(&tab);
        }
        Look {
            panel: controller.sidebar().picked_panel(),
            overview: controller.workspace().shown_overview(),
            open: controller.sidebar().panel_open(),
            width: controller.sidebar().panel_width(),
            collapsed: controller.tabs().current().is_some_and(|tab| tab.sidebar_collapsed()),
        }
    }
}

/// Shows `target` in place of `shown`, which leaves the screen.
pub(super) fn swap(shown: &WindowController, target: &WindowController) {
    let Some(window) = shown.window() else { return };
    let look = Look::of(shown);
    // One transaction lays out and draws both windows once, where each step would commit its own.
    still(|| {
        target
            .workspace()
            .come_back_at(window.frame(), Some(&window), Some(&look));
        shown.workspace().take_away();
    });
}

impl Workspace<'_> {
    /// The tabs `open` in the order they come back in, the tab group's first, while the window is off screen.
    pub(in crate::window) fn order_off_screen(&self, open: &[Rc<TabWindow>]) -> Option<Vec<Rc<TabWindow>>> {
        let away = self.state.away.borrow();
        let away = away.as_ref()?;
        let apart = away.apart.iter().map(|(tab, _)| tab);
        let mut ordered: Vec<Rc<TabWindow>> = away.tabs.iter().chain(apart).cloned().collect();
        order::follow_open(&mut ordered, &mut Vec::<(_, ())>::new(), open);
        Some(ordered)
    }

    /// Puts `tab`, opened while the window is off screen, beside `anchor` in the order the tabs come back in, as
    /// AppKit keeps no order among windows out of their tab group; whether the window is off screen.
    pub(in crate::window) fn place_away(&self, tab: &Rc<TabWindow>, anchor: &Rc<TabWindow>, order: Order) -> bool {
        let mut away = self.state.away.borrow_mut();
        let Some(away) = away.as_mut() else { return false };
        order::put_beside(&mut away.tabs, tab, anchor, order);
        true
    }

    /// Breaks up the tab group the window kept whole off screen into windows of their own, as AppKit would order in
    /// another of its tabs when the one in front closes, and as a switch in full screen moves the tabs one by one.
    pub(in crate::window) fn loosen(&self) {
        if !self.is_away() {
            return;
        }
        let group = self.controller.tabs().all().into_iter().find_map(|tab| {
            let tabbed = tab.window().tabbedWindows()?;
            (tabbed.len() > 1).then_some(tabbed)
        });
        let Some(tabbed) = group else { return };
        let Some(selected) = tabbed
            .firstObject()
            .and_then(|member| member.tabGroup()?.selectedWindow())
        else {
            return;
        };
        still(|| {
            for member in tabbed.iter().filter(|member| !std::ptr::eq(&**member, &*selected)) {
                hide(&member);
            }
        });
    }

    /// Takes the window off screen with every tab, keeping their order for when it shows again.
    pub(in crate::window) fn take_away(&self) {
        if self.is_away() {
            return;
        }
        let tabs = keep_away(self.controller);
        // Taking the selected tab out of its group has AppKit move the tab bar to the next one and order it in.
        let selected = |tab: &&Rc<TabWindow>| {
            tab.window().tabbedWindows().is_some_and(|_| {
                tab.window()
                    .tabGroup()
                    .and_then(|group| group.selectedWindow())
                    .is_some_and(|front| std::ptr::eq(&*front, &*tab.window()))
            })
        };
        let front = tabs.iter().find(selected).cloned();
        let grouped: Vec<Retained<NSWindow>> = front
            .as_ref()
            .and_then(|front| front.window().tabbedWindows())
            .map(|tabbed| tabbed.iter().collect())
            .unwrap_or_default();
        let (together, apart): (Vec<&Rc<TabWindow>>, Vec<&Rc<TabWindow>>) = tabs
            .iter()
            .partition(|tab| grouped.iter().any(|window| std::ptr::eq(&**window, &*tab.window())));
        still(|| {
            for tab in apart {
                hide(&tab.window());
            }
            // A tab that has just joined the group can still be on screen beside the one in front.
            let kept = front.as_ref().is_some_and(|front| set_aside(&front.window()))
                && together
                    .iter()
                    .filter(|tab| tab.window().isVisible())
                    .all(|tab| set_aside(&tab.window()));
            if kept {
                for tab in together {
                    tab.window().setExcludedFromWindowsMenu(true);
                }
                return;
            }
            let (selected, others): (Vec<&Rc<TabWindow>>, Vec<&Rc<TabWindow>>) = together
                .into_iter()
                .partition(|tab| front.as_ref().is_some_and(|front| Rc::ptr_eq(front, tab)));
            for tab in others.into_iter().chain(selected) {
                hide(&tab.window());
            }
        });
    }

    /// Brings the window back from off screen, or shows it for the first time, at `place` behind `below` if given,
    /// with the sidebar as `look` has it, and makes it key.
    pub(super) fn come_back_at(&self, place: NSRect, below: Option<&NSWindow>, look: Option<&Look>) {
        let Some((front, regrouped)) = self.bring_back(place, below) else {
            return;
        };
        comes_forward(self.controller, &front, look, regrouped);
    }

    /// Groups the window's tabs anew in their order out of sight at `place`, the one in front ordered in behind
    /// `below`, else in front; the tab in front, and whether the tab group was built anew.
    fn bring_back(&self, place: NSRect, below: Option<&NSWindow>) -> Option<(Rc<TabWindow>, bool)> {
        let Coming { together, front, apart } = coming(self.controller)?;
        let index = together.iter().position(|tab| Rc::ptr_eq(tab, &front)).unwrap_or(0);
        self.controller.restoring().moves_to(place);
        let windows = |tabs: &[Rc<TabWindow>]| -> Vec<Retained<NSWindow>> {
            tabs.iter().map(|tab| tab.window().clone()).collect()
        };
        place_all(&windows(&together), Some(place));
        let regrouped = regroup(
            &front.window(),
            &windows(&together[..index]),
            &windows(&together[index + 1..]),
            below,
            || {},
        );
        for (tab, frame) in apart {
            tab.window().setFrame_display(frame, false);
            tab.window().setExcludedFromWindowsMenu(false);
            tab.window()
                .orderWindow_relativeTo(NSWindowOrderingMode::Below, front.window().windowNumber());
        }
        Some((front, regrouped))
    }

    /// Takes on the sidebar of the workspace whose place the window takes: its panel, open or closed, and its width.
    fn take_look(&self, look: &Look) {
        self.controller
            .sidebar()
            .set_saved_panel_width(super::super::sidebar::activity_width() + look.width);
        // What the central workspace has beside its conversation stands in this panel only.
        let panel = look
            .panel
            .map(|panel| if self.is_central() { Panel::Central } else { panel });
        if let Some(panel) = panel {
            self.controller
                .sidebar()
                .show_panel(first_shown(panel, &activity_bar::hidden()));
        }
        if self.controller.sidebar().panel_open() != look.open {
            self.controller.sidebar().set_panel_open(look.open);
        }
        if let (Some(other), Some(own)) = (&look.overview, self.shown_overview()) {
            self.controller.context().beyond().central.stand_as(&own, other);
        }
    }
}

/// The tabs of a workspace about to show: the tab group's in their order with those opened while away at its end, the
/// one in front, and those apart with where they were.
pub(super) struct Coming {
    pub(super) together: Vec<Rc<TabWindow>>,
    pub(super) front: Rc<TabWindow>,
    pub(super) apart: Vec<(Rc<TabWindow>, NSRect)>,
}

/// What `controller`, off screen or new, brings along to show, ending its time away.
pub(super) fn coming(controller: &WindowController) -> Option<Coming> {
    let away = controller.workspace().state.away.borrow_mut().take();
    let open = controller.tabs().all();
    let (mut together, front, mut apart) = match away {
        // A tab selected while away comes back in front.
        Some(away) => (away.tabs, controller.tabs().current().or(Some(away.front)), away.apart),
        None => (controller.tabs().ordered(), controller.tabs().current(), Vec::new()),
    };
    order::follow_open(&mut together, &mut apart, &open);
    let front = front
        .filter(|front| open.iter().any(|own| Rc::ptr_eq(own, front)))
        .or_else(|| together.first().cloned())?;
    Some(Coming { together, front, apart })
}

/// Keeps what `controller`'s window needs to come back as it was, which makes it away: the tab group's tabs in their
/// order, the one in front, and those apart with where they are; every tab.
pub(super) fn keep_away(controller: &WindowController) -> Vec<Rc<TabWindow>> {
    let tabs = controller.tabs().ordered();
    let Some(front) = controller.tabs().current().or_else(|| tabs.first().cloned()) else {
        return tabs;
    };
    controller.sidebar().remember_width(&front);
    let grouped: Vec<Retained<NSWindow>> = front
        .window()
        .tabbedWindows()
        .map(|tabbed| tabbed.iter().collect())
        .unwrap_or_else(|| vec![front.window()]);
    let (together, apart): (Vec<Rc<TabWindow>>, Vec<Rc<TabWindow>>) = tabs
        .iter()
        .cloned()
        .partition(|tab| grouped.iter().any(|window| std::ptr::eq(&**window, &*tab.window())));
    let apart = apart
        .into_iter()
        .map(|tab| {
            let frame = tab.window().frame();
            (tab, frame)
        })
        .collect();
    *controller.workspace().state.away.borrow_mut() = Some(Away {
        tabs: together,
        front,
        apart,
    });
    tabs
}

/// `controller`'s window, its tab `front` in its place, comes forward and takes on `look`'s sidebar; `regrouped` when
/// its tab group was built anew, whose tabs need their titles again.
pub(super) fn comes_forward(
    controller: &WindowController,
    front: &Rc<TabWindow>,
    look: Option<&Look>,
    regrouped: bool,
) {
    if let Some(look) = look {
        controller.workspace().take_look(look);
    }
    if regrouped {
        controller.tabs().reshow_titles();
    }
    controller.folder().attach_in_front();
    controller.workspace().refresh_panel();
    front.window().makeKeyAndOrderFront(None);
    controller.tabs().make_current(front);
    let collapsed = look.map_or_else(|| front.sidebar_collapsed(), |look| look.collapsed);
    controller.sidebar().fit(front, collapsed);
    controller.tabs().sync_tab_bar(front);
    controller.tabs().list_fronts();
    crate::window::folder::ask_waiting_trust(controller);
}
