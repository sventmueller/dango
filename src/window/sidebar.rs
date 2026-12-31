//! The sidebar of a window, one per folder (E60): the activity bar and the panel beside it, which move into the window
//! tab in front at the width they had; which panel shows, the symbols of the activity bar and their marks, keeping it
//! below the toolbar, and moving the focus into a panel.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSLayoutConstraint, NSView};

use super::activity_bar::ActivityBar;
use super::panels::Panels;
use super::tabs::{self, TabWindow};
use super::{Panel, WindowController};
use crate::util::{activate, auto_layout};
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
mod shape;

use shape::Shape;
pub(super) use shape::first_shown;

/// How far the activity bar and the panel reach above the sidebar's safe area, which puts their first symbol and title
/// level with the top edge of the tabs, which start where the safe area does.
pub(crate) const SIDEBAR_RAISE: f64 = 11.0;
/// How far the panel reaches under the activity bar, so that its content keeps the same distance from the symbols as
/// the symbols keep from the window's edge.
const PANEL_UNDER_ACTIVITY: f64 = 8.5;
/// The width of the activity bar at the default interface size, which stays when the panel beside it is closed.
pub(crate) const ACTIVITY_WIDTH: f64 = 44.0;
pub(crate) const PANEL_DEFAULT_WIDTH: f64 = 260.0;

/// How long a panel's page stays in the sidebar after another panel showed, so switching back and forth is cheap and
/// a move of the sidebar into another window tab later moves only the page that shows.
const LEAVE_OUT: std::time::Duration = std::time::Duration::from_secs(2);

/// The width of the activity bar at the interface size the user chose.
pub(crate) fn activity_width() -> f64 {
    ide_ui_common::ui_size::scaled(ACTIVITY_WIDTH)
}

/// The folder's sidebar: how it looks and its views.
#[derive(Default)]
pub(super) struct State {
    shape: Shape,
    activity: RefCell<Option<ActivityBar>>,
    panels: RefCell<Option<Panels>>,
    /// The activity bar and the panel beside it, which the window tab in front shows.
    view: RefCell<Option<Retained<NSView>>>,
    /// The central workspace's panel showed at the last start and comes back once the server says it has one.
    awaits_central: Cell<bool>,
    /// Keeps the sidebar's top below the toolbar, which in full screen reaches further down than its safe area.
    below_toolbar: RefCell<Option<Retained<NSLayoutConstraint>>>,
}

pub(crate) fn symbol_hidden(panel: Panel) -> bool {
    super::activity_bar::hidden().contains(&panel)
}

/// A window's sidebar with the state it owns, through which the window and its parts reach it.
pub(crate) struct Sidebar<'a> {
    controller: &'a WindowController,
    state: &'a State,
}

impl WindowController {
    pub(crate) fn sidebar(&self) -> Sidebar<'_> {
        Sidebar {
            controller: self,
            state: &self.ivars().sidebar,
        }
    }
}

impl Sidebar<'_> {
    /// Builds the sidebar, the activity bar and the panel beside it, which moves into the window tab in front.
    pub(super) fn build(&self) {
        let mtm = self.controller.mtm();
        let sidebar_view = NSView::new(mtm);
        let activity = ActivityBar::new(mtm, self.controller);
        let panels = Panels::new(mtm, self.controller, self.controller.folder().project().as_deref());
        sidebar_view.addSubview(panels.view());
        sidebar_view.addSubview(activity.view());
        let guide = sidebar_view.safeAreaLayoutGuide();
        let activity_width = activity.view().widthAnchor().constraintEqualToConstant(ACTIVITY_WIDTH);
        auto_layout(&[activity.view(), panels.view()]);
        let under_title_bar = activity
            .view()
            .topAnchor()
            .constraintEqualToAnchor_constant(&guide.topAnchor(), -SIDEBAR_RAISE);
        // Below required, so that the toolbar of full screen, which the safe area leaves out, pushes the sidebar down.
        under_title_bar.setPriority(999.0);
        activate([
            activity
                .view()
                .leadingAnchor()
                .constraintEqualToAnchor(&sidebar_view.leadingAnchor()),
            under_title_bar,
            activity
                .view()
                .bottomAnchor()
                .constraintEqualToAnchor(&sidebar_view.bottomAnchor()),
            activity_width.clone(),
            panels
                .view()
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&activity.view().trailingAnchor(), -PANEL_UNDER_ACTIVITY),
            panels
                .view()
                .trailingAnchor()
                .constraintEqualToAnchor(&sidebar_view.trailingAnchor()),
            panels
                .view()
                .topAnchor()
                .constraintEqualToAnchor(&activity.view().topAnchor()),
            panels
                .view()
                .bottomAnchor()
                .constraintEqualToAnchor(&sidebar_view.bottomAnchor()),
        ]);
        let below_toolbar = activity
            .view()
            .topAnchor()
            .constraintGreaterThanOrEqualToAnchor_constant(&sidebar_view.topAnchor(), -SIDEBAR_RAISE);
        below_toolbar.setActive(true);
        self.follow_interface_size(&activity_width);
        let state = self.state;
        *state.below_toolbar.borrow_mut() = Some(below_toolbar);
        *state.activity.borrow_mut() = Some(activity);
        *state.panels.borrow_mut() = Some(panels);
        *state.view.borrow_mut() = Some(sidebar_view);
        self.controller.workspace().install_panel();
        self.leave_out_symbols(&super::activity_bar::hidden());
        self.follow_central(self.controller.context().central().waiting());
    }

    /// Keeps the activity bar, held at its width by `width`, at the interface size, and the sidebar in front as wide as
    /// the activity bar and the panel beside it then are.
    fn follow_interface_size(&self, width: &NSLayoutConstraint) {
        let controller = objc2::rc::Weak::from(self.controller);
        let first = Cell::new(true);
        ide_ui_common::ui_size::keep(width, ide_ui_common::ui_size::Aspect::Length, move |width| {
            width.setConstant(activity_width());
            if !first.replace(false)
                && let Some(controller) = controller.load()
                && let Some(tab) = controller.tabs().current()
            {
                controller.sidebar().fit(&tab, tab.sidebar_collapsed());
            }
        });
    }

    /// Moves the sidebar's first symbol and title below the toolbar of the window tab in front, as far as it reaches now.
    pub(super) fn follow_toolbar(&self) {
        let reach = self.controller.tabs().current().map_or(0.0, |tab| tab.toolbar_reach());
        self.keep_below_toolbar(reach);
    }

    /// Keeps the sidebar's first symbol and title clear of a toolbar that reaches `toolbar` down from the sidebar's top.
    fn keep_below_toolbar(&self, toolbar: f64) {
        if let Some(constraint) = self.state.below_toolbar.borrow().as_ref() {
            let constant = toolbar - SIDEBAR_RAISE;
            // The frames of the documents' column change at every step of a drag, mostly leaving the toolbar as it was.
            if constraint.constant() != constant {
                constraint.setConstant(constant);
            }
        }
    }

    /// The sidebar leaves `previous` for `next`: its width and the inspector's are kept, `previous` keeps a picture of
    /// it while its window stays on screen beside, and the panels let go of the pages that do not show. Whether the
    /// sidebar of `previous` was folded away.
    pub(super) fn leaves(&self, previous: &TabWindow, next: &TabWindow) -> bool {
        let collapsed = previous.sidebar_collapsed();
        self.remember_width(previous);
        self.controller.inspector().remember(previous);
        match self.state.view.borrow().as_ref() {
            Some(view) if stays_on_screen(previous, next) => previous.keep_picture_of(view),
            _ => previous.forget_picture(),
        }
        if let Some(panels) = self.state.panels.borrow().as_ref() {
            panels.leave_out_hidden();
        }
        collapsed
    }

    /// The sidebar moves into `tab`, which came to the front, at the width it had, folded away when `collapsed`; the
    /// inspector follows it.
    pub(super) fn joins(&self, tab: &Rc<TabWindow>, collapsed: bool) {
        if let Some(view) = self.state.view.borrow().as_ref() {
            tab.adopt_sidebar(view);
        }
        self.fit(tab, collapsed);
        self.controller.inspector().follows(tab);
    }

    /// Gives `tab`, on screen beside the tab in front, a picture of the sidebar, unless it has one.
    pub(super) fn picture_sidebar_in(&self, tab: &TabWindow) {
        if tab.has_picture() {
            return;
        }
        if let Some(view) = self.state.view.borrow().as_ref() {
            tab.keep_picture_of(view);
        }
    }

    /// Shows the folder's tree with `buttons` in the title row of the files panel, as a folder opens.
    pub(super) fn set_files_page(&self, page: &NSView, buttons: &NSView) {
        if let Some(panels) = self.state.panels.borrow().as_ref() {
            panels.set_files(page, buttons);
        }
    }

    /// Tells the panels the window shows another folder now.
    pub(super) fn panels_follow_project(&self) {
        if let Some(panels) = self.state.panels.borrow().as_ref() {
            panels.set_project(self.controller.folder().project().as_deref());
        }
        self.controller.workspace().install_panel();
    }

    /// The width of the panel beside the activity bar, as the user left it.
    pub(super) fn panel_width(&self) -> f64 {
        self.state.shape.width()
    }

    /// Takes the panel width of the last save, `width` of the whole sidebar.
    pub(super) fn set_saved_panel_width(&self, width: f64) {
        self.state.shape.take_width(width, activity_width());
    }

    /// The panel picked last, whether or not the sidebar shows it.
    pub(super) fn picked_panel(&self) -> Option<Panel> {
        self.state.shape.picked()
    }

    pub(super) fn panel_open(&self) -> bool {
        self.state.shape.is_open()
    }

    /// Counts the panel beside the activity bar as open, which a new window starts with before it shows.
    pub(super) fn start_with_panel_open(&self) {
        self.state.shape.set_open(true);
    }

    /// Keeps the width the user gave the sidebar in `tab`.
    pub(super) fn remember_width(&self, tab: &TabWindow) {
        self.state
            .shape
            .follow(tab.sidebar_width(), activity_width(), tab.window().isVisible());
    }

    /// Gives the sidebar of `tab` the width it has in the other tabs, which a tab that has not shown yet takes only
    /// held there; the user may drag it again once the tab is laid out.
    pub(super) fn fit(&self, tab: &TabWindow, collapsed: bool) {
        let shape = &self.state.shape;
        let width = shape.sidebar_width(activity_width());
        // A tab laid out at that width already keeps it, and pinning it again would lay out its window anew; one that
        // came laid out so, as a new window tab does, still needs the range the user may drag it in.
        if tab.sidebar_collapsed() == collapsed && (tab.sidebar_width() - width).abs() < 0.5 {
            let (narrowest, widest) = shape.range(activity_width());
            tab.release_sidebar(narrowest, widest);
            return;
        }
        tab.pin_sidebar(width, collapsed);
        if shape.is_open() {
            // The tab itself, not the one in front then: another may come to the front meanwhile, and the held one
            // would stay held.
            let window = Retained::as_ptr(&tab.window()) as usize;
            self.controller.later(move |controller| {
                let sidebar = controller.sidebar();
                if sidebar.panel_open()
                    && let Some(tab) = controller.tabs().at(window)
                {
                    let (narrowest, widest) = sidebar.state.shape.range(activity_width());
                    tab.release_sidebar(narrowest, widest);
                }
            });
        }
    }

    /// `activate_panel` for a command of the user, who wants to see the panel: a sidebar folded away comes back.
    pub(crate) fn reveal_panel(&self, panel: Panel) {
        self.activate_panel(panel);
        if may_show(panel)
            && let Some(tab) = self.controller.tabs().current()
            && tab.sidebar_collapsed()
        {
            tab.toggle_sidebar();
        }
    }

    fn is_folded(&self) -> bool {
        self.controller
            .tabs()
            .current()
            .is_some_and(|tab| tab.sidebar_collapsed())
    }

    /// Shows `panel` beside the activity bar, opening its place if it is closed; the panel that already shows stays
    /// open, and a sidebar folded away stays so.
    pub(crate) fn activate_panel(&self, panel: Panel) {
        if !may_show(panel) {
            return;
        }
        let _interval = ide_core::signpost::begin(ide_core::signpost::name!("panel"));
        self.controller.mark_action();
        self.state.awaits_central.set(false);
        if !self.panel_open() {
            self.set_panel_open(true);
        }
        self.show_panel(panel);
    }

    /// Shows `panel`, the one a window opens with; the central workspace's waits for the server to say it has one.
    pub(super) fn start_with(&self, panel: Panel) {
        self.show_panel(panel);
        let waits = panel == Panel::Central && self.picked_panel() != Some(panel);
        self.state.awaits_central.set(waits);
    }

    /// The central workspace came or went, or something of it changed: its symbol follows with the number of what waits.
    pub(super) fn follow_central(&self, waiting: usize) {
        let is_there = !self.controller.workspace().lacks(Panel::Central);
        let had_symbol = self.state.activity.borrow().as_ref().is_some_and(|activity| {
            activity.set_count(Panel::Central, waiting);
            activity.has_symbol(Panel::Central)
        });
        if is_there != had_symbol {
            self.leave_out_symbols(&super::activity_bar::hidden());
        }
        if is_there && self.state.awaits_central.get() {
            self.state.awaits_central.set(false);
            self.show_panel(Panel::Central);
        }
    }

    pub(super) fn show_panel(&self, panel: Panel) {
        let panel = if self.controller.workspace().lacks(panel) {
            first_shown(Panel::Workspaces, &super::activity_bar::hidden())
        } else {
            panel
        };
        if panel == Panel::Central {
            self.controller.workspace().install_overview();
        }
        let panel = if crate::window::remote_of(self.controller).is_some() && !crate::window::remote::offers(panel) {
            Panel::Agents
        } else {
            panel
        };
        self.controller.folder().attach_panel(panel);
        let state = self.state;
        state.shape.pick(panel);
        if let Some(panels) = state.panels.borrow().as_ref() {
            panels.show(panel);
        }
        let id = self.controller.id();
        crate::util::main_after(LEAVE_OUT, move || {
            if let Some(controller) = crate::window::by_id(id)
                && let Some(panels) = controller.sidebar().state.panels.borrow().as_ref()
            {
                panels.leave_out_hidden();
            }
        });
        if let Some(activity) = state.activity.borrow().as_ref() {
            activity.select(Some(panel));
        }
        self.panel_came_into_view();
    }

    /// The panel the sidebar shows came into view: the panels that read their data only once shown read it now.
    fn panel_came_into_view(&self) {
        match self.shown_panel() {
            Some(Panel::Workspaces) => self.controller.workspace().refresh_panel(),
            Some(panel) => self.controller.folder().came_into_view(panel),
            None => {}
        }
    }

    pub(crate) fn shown_panel(&self) -> Option<Panel> {
        self.state.shape.shown()
    }

    /// Hides the activity bar's symbols of `hidden`; a hidden panel that showed gives way to the first that still has
    /// its symbol.
    pub(super) fn leave_out_symbols(&self, hidden: &[Panel]) {
        let hidden = &self.controller.workspace().with_lacking(hidden);
        if let Some(activity) = self.state.activity.borrow().as_ref() {
            activity.leave_out(hidden);
        }
        if let Some(next) = self.state.shape.gives_way(hidden) {
            let open = self.panel_open();
            self.show_panel(next);
            if !open && let Some(activity) = self.state.activity.borrow().as_ref() {
                activity.select(None);
            }
        }
    }

    /// Puts the keyboard focus into the panel beside the activity bar while it shows, else back into the active tab;
    /// nowhere while the sidebar is folded away.
    pub(super) fn focus_panel(&self) {
        if self.is_folded() {
            return;
        }
        let Some(window) = self.controller.window() else { return };
        // The search's first view that takes the focus is the replace chevron before its field.
        if self.shown_panel() == Some(Panel::Search) {
            if self.controller.folder().is_loading() {
                return self.controller.folder().when_ready(|controller| {
                    let sidebar = controller.sidebar();
                    if sidebar.shown_panel() == Some(Panel::Search) && !sidebar.is_folded() {
                        controller.folder().focus_search();
                    }
                });
            }
            if self.controller.folder().focus_search() {
                return;
            }
        }
        let page = self.state.panels.borrow().as_ref().and_then(Panels::shown_page);
        let target = page
            .as_deref()
            .filter(|_| self.panel_open())
            .and_then(tabs::first_responder_in);
        if let Some(view) = target {
            window.makeFirstResponder(Some(&view));
            return;
        }
        let focus = window
            .firstResponder()
            .and_then(|responder| Retained::downcast::<NSView>(responder).ok());
        let in_panel = self
            .state
            .panels
            .borrow()
            .as_ref()
            .is_some_and(|panels| focus.is_some_and(|focus| focus.isDescendantOf(panels.view())));
        if in_panel
            && let Some(tab) = self.controller.tabs().current()
            && let Some(document) = tab.focused()
        {
            tab.activate(document.id);
        }
    }

    /// Opens or closes the panel beside the activity bar, which stays.
    pub(super) fn set_panel_open(&self, open: bool) {
        let Some(tab) = self.controller.tabs().current() else {
            return;
        };
        if let Some(panels) = self.state.panels.borrow().as_ref() {
            panels.view().setHidden(!open);
        }
        if !open {
            self.remember_width(&tab);
        }
        self.state.shape.set_open(open);
        if open {
            self.panel_came_into_view();
        }
        self.fit(&tab, tab.sidebar_collapsed());
        if let Some(activity) = self.state.activity.borrow().as_ref() {
            activity.select(self.shown_panel());
        }
    }

    /// Names `words`, such as a failed CI run, in the tooltip of `panel`'s symbol; `None` names only the panel.
    pub(crate) fn set_symbol_status(&self, panel: Panel, words: Option<&str>) {
        if let Some(activity) = self.state.activity.borrow().as_ref() {
            activity.set_status(panel, words);
        }
        if panel == Panel::Ci {
            super::welcome::status_changed(self.controller);
        }
    }

    /// Names `count` changes in the tooltip of `panel`'s symbol.
    pub(crate) fn set_symbol_count(&self, panel: Panel, count: usize) {
        if let Some(activity) = self.state.activity.borrow().as_ref() {
            activity.set_count(panel, count);
        }
        if panel == Panel::Git {
            super::welcome::status_changed(self.controller);
        }
    }

    /// Shows `errors` and `warnings` on the Problems symbol, which shows only while there are any.
    pub(crate) fn set_problem_counts(&self, errors: usize, warnings: usize) {
        if let Some(activity) = self.state.activity.borrow().as_ref() {
            activity.set_problems(super::activity_bar::Levels { errors, warnings });
        }
    }

    /// Greys the symbols of the panels a remote workspace does not offer yet, with the reason, and shows its agents in
    /// place of such a panel; a folder of this Mac offers them all again.
    pub(super) fn follow_remote(&self) {
        let remote = crate::window::remote_of(self.controller).is_some();
        let offered = |panel: Panel| !remote || crate::window::remote::offers(panel);
        if let Some(activity) = self.state.activity.borrow().as_ref() {
            activity.offer_only(&offered, crate::window::remote::unavailable());
        }
        if self.picked_panel().is_some_and(|panel| !offered(panel)) {
            self.show_panel(Panel::Agents);
        }
    }

    pub(crate) fn set_panel_page(&self, panel: Panel, view: &NSView) {
        if let Some(panels) = self.state.panels.borrow().as_ref() {
            panels.set_page(panel, view);
        }
    }

    /// Empties the page and the title row of `panel`, which lets go of its views.
    pub(super) fn clear_panel(&self, panel: Panel) {
        if let Some(panels) = self.state.panels.borrow().as_ref() {
            panels.clear(panel);
        }
    }

    /// Shows `view` at the end of the title row of `panel`.
    pub(crate) fn set_panel_accessory(&self, panel: Panel, view: &NSView) {
        if let Some(panels) = self.state.panels.borrow().as_ref() {
            panels.set_accessory(panel, view);
        }
    }
}

/// Whether there is `panel` at all; the workspaces' and the central one's only while workspaces are on.
fn may_show(panel: Panel) -> bool {
    !matches!(panel, Panel::Central | Panel::Workspaces) || super::workspaces::enabled()
}

/// Whether the window of `previous` stays on screen once `next` comes to the front: it is visible and not in the tab
/// group of `next`, whose selected window is the only one of the group on screen.
fn stays_on_screen(previous: &TabWindow, next: &TabWindow) -> bool {
    let group = |tab: &TabWindow| tab.window().tabGroup().map(|group| Retained::as_ptr(&group));
    previous.window().isVisible() && (group(previous).is_none() || group(previous) != group(next))
}
