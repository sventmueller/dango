//! The views of the Agents panel and the list they show; what a click in them does is its [`PanelOwner`]'s.

pub(crate) mod agents;
pub(crate) mod rows;
pub(crate) mod sessions;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use ide_thread::ThreadId;
use ide_ui_common::build;
use ide_ui_common::panel::{ACCESSORY_INSET, HeldReload};
use ide_ui_common::reading::Reading;
use ide_ui_common::ui_size;
use ide_ui_common::util::ns;
use ide_ui_common::workspace_host::Workspace;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSAccessibility, NSMenu, NSMenuItem, NSOutlineView, NSScrollView, NSStackView};
use splat_i18n::t;

use crate::thread_records::Store;
use sessions::{Node, Source};

/// How far the panel's content keeps from the sidebar's leading edge: as far as the panel's title; at the trailing
/// edge it ends with the title's button.
const SIDE: f64 = 8.0;

/// Who holds the panels: reads what they list and does what the user chooses in them. Panels are named by their id.
pub(crate) trait PanelOwner {
    /// Reads the lists of `panel` again in the background.
    fn reload_soon(self: Rc<Self>, panel: &AgentPanel);
    /// Shows the session of the row `node`: the tab it is open in, else a new one that resumes it.
    fn open_row(self: Rc<Self>, panel: usize, node: Node);
    /// Shows the archive in place of the sessions, or the sessions again.
    fn toggle_archive(self: Rc<Self>, panel: usize);
    /// Asks for a new name of the thread `id`, which the list shows as `listed`.
    fn rename(self: Rc<Self>, mtm: MainThreadMarker, panel: usize, id: &ThreadId, listed: Option<&str>);
    fn set_archived(self: Rc<Self>, id: &ThreadId, archived: bool);
    fn is_bookmarked(self: Rc<Self>, id: &ThreadId) -> bool;
    fn set_bookmarked(self: Rc<Self>, id: &ThreadId, on: bool);
    /// The entry that hands the thread `id` over to another agent, where a tab of the panel's window has it open.
    fn hand_over_item(&self, panel: usize, id: &ThreadId) -> Option<Retained<NSMenuItem>>;
    fn panel(&self, panel: usize) -> Option<Rc<AgentPanel>>;
    /// The agents a session can start with now, then the way to the settings that install the others.
    fn session_menu(&self, target: &agents::Target) -> Retained<NSMenu>;
    /// Starts a session in the window of `controller` with the agent `id` from the registry.
    fn open_new(self: Rc<Self>, controller: &Workspace, id: &str);
    fn manage_agents(&self, mtm: MainThreadMarker);
    /// Stops the agents other agents started.
    fn stop_led(&self);
}

/// The panel of one window.
pub(crate) struct AgentPanel {
    /// The panel's id among the open ones, which callbacks carry.
    pub(crate) id: usize,
    pub(crate) controller: Workspace,
    pub(crate) root: std::path::PathBuf,
    pub(crate) view: Retained<NSStackView>,
    pub(crate) sessions: Retained<NSOutlineView>,
    pub(crate) sessions_source: Retained<Source>,
    /// What the panel shows over its list while the folder has no session.
    pub(crate) empty: Retained<NSStackView>,
    pub(crate) scheduled: Cell<bool>,
    /// The reading of the lists, of the archive or else of the sessions.
    pub(crate) reading: RefCell<Reading<bool>>,
    pub(crate) agents: agents::Agents,
    pub(crate) held: HeldReload,
    /// A reading waits, as the panel was out of view or its workspace off the screen.
    pub(crate) missed: Cell<bool>,
}

#[derive(Default)]
pub(crate) struct AgentPanels {
    pub(crate) panels: RefCell<Vec<Rc<AgentPanel>>>,
    pub(crate) last_id: Cell<usize>,
    pub(crate) store: Store,
}

impl AgentPanels {
    /// The panel of `controller`'s window; the panels of closed windows are let go on the way.
    pub(crate) fn of(&self, controller: &Workspace) -> Option<Rc<AgentPanel>> {
        let mut panels = self.panels.borrow_mut();
        panels.retain(|p| p.controller.is_open());
        panels.iter().find(|p| p.controller == *controller).cloned()
    }

    pub(crate) fn by_key(&self, key: usize) -> Option<Rc<AgentPanel>> {
        self.panels.borrow().iter().find(|p| p.id == key).cloned()
    }
}

impl AgentPanel {
    /// The panel of `controller`'s window on the folder `root`, under an id `panels` never gave out before.
    pub(crate) fn new(
        panels: &AgentPanels,
        owner: &Weak<dyn PanelOwner>,
        controller: &Workspace,
        root: PathBuf,
    ) -> Rc<AgentPanel> {
        let mtm = controller.mtm();
        let agents = agents::Agents::new(controller, owner.clone());
        let (sessions, sessions_source) = sessions::outline(mtm);
        let empty = agents.empty_state();
        let view = build::column(mtm, 8.0, &[]);
        ui_size::keep(&*view, ui_size::Aspect::Insets, |view| {
            view.setEdgeInsets(objc2_foundation::NSEdgeInsets {
                top: 0.0,
                left: SIDE,
                bottom: ui_size::scaled(8.0),
                right: ACCESSORY_INSET,
            });
        });
        let ids = &panels.last_id;
        ids.set(ids.get() + 1);
        let panel = Rc::new(AgentPanel {
            id: ids.get(),
            controller: *controller,
            root,
            view,
            sessions,
            sessions_source,
            empty,
            scheduled: Cell::new(false),
            reading: RefCell::default(),
            agents,
            held: HeldReload::default(),
            missed: Cell::new(false),
        });
        let (weak, showing) = (Rc::downgrade(&panel), owner.clone());
        let came = move || {
            if let Some(panel) = weak.upgrade()
                && (panel.held.catch_up(&panel.sessions) || panel.missed.get())
                && let Some(owner) = showing.upgrade()
            {
                owner.reload_soon(&panel);
            }
        };
        HeldReload::watch(&panel.view, came.clone());
        crate::in_view::watch_view(&panel.view, came, None);
        panel.sessions_source.set_panel(panel.id, owner.clone());
        let led = panel.agents.led();
        panel.view.addArrangedSubview(led);
        led.widthAnchor()
            .constraintEqualToAnchor_constant(&panel.view.widthAnchor(), -SIDE - ACCESSORY_INSET)
            .setActive(true);
        let scroll = scroll(mtm, &panel.sessions);
        panel.view.addArrangedSubview(&scroll);
        scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
        scroll
            .widthAnchor()
            .constraintEqualToAnchor_constant(&panel.view.widthAnchor(), -SIDE - ACCESSORY_INSET)
            .setActive(true);
        panel.sessions.setAccessibilityLabel(Some(&ns(t("Sitzungen"))));
        panel.place_empty_state(&scroll);
        panel
    }

    /// Lays the empty state over the list rather than in its place, so that the list's context menu still offers the
    /// archive.
    fn place_empty_state(&self, scroll: &NSScrollView) {
        let empty = &self.empty;
        empty.setHidden(true);
        self.view.addSubview(empty);
        empty.setTranslatesAutoresizingMaskIntoConstraints(false);
        let raised = empty
            .centerYAnchor()
            .constraintEqualToAnchor_constant(&scroll.centerYAnchor(), -40.0);
        ui_size::follow_length(&raised, -40.0);
        raised.setActive(true);
        empty
            .centerXAnchor()
            .constraintEqualToAnchor(&scroll.centerXAnchor())
            .setActive(true);
        empty
            .widthAnchor()
            .constraintLessThanOrEqualToAnchor(&scroll.widthAnchor())
            .setActive(true);
    }

    /// Whether a reading waits, because the panel is out of view; it then runs on coming back.
    pub(crate) fn misses(&self) -> bool {
        let away = crate::in_view::out_of_view(&self.sessions);
        self.missed.set(away);
        away
    }

    pub(crate) fn controller(&self) -> Option<Workspace> {
        self.controller.load()
    }

    pub(crate) fn shows_archive(&self) -> bool {
        *self.reading.borrow().source()
    }
}

fn scroll(mtm: objc2::MainThreadMarker, outline: &NSOutlineView) -> Retained<NSScrollView> {
    let scroll = NSScrollView::new(mtm);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setDrawsBackground(false);
    scroll.setDocumentView(Some(outline));
    scroll
}
