//! Opening windows: the one that shows a folder already, a new one, or one off screen; and building a window with its
//! first tab from what was kept of it.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, msg_send};
use objc2_app_kit::NSWindow;

use super::{
    Ivars, WindowController, WindowId, account_menu, activity_bar, agent_choices, commands, documents, folder, frame,
    inspector, layout, new_tab_button, notice, sidebar, ticks, welcome, workspaces,
};
use crate::window::AppContext;
use ide_window_model::reopen::{Open, Reopen, reopen};

impl WindowController {
    /// Brings the window of `project` to the front, or puts it into an empty window, or opens a new one.
    pub(crate) fn open(
        cx: &Rc<AppContext>,
        mtm: MainThreadMarker,
        project: Option<PathBuf>,
    ) -> Retained<WindowController> {
        let open = cx.windows();
        let existing = match &project {
            Some(path) => open
                .find(|w| w.folder().project().as_deref() == Some(path))
                .or_else(|| open.find(|w| w.folder().project().is_none() && !w.workspace().is_central())),
            None => None,
        };
        if let Some(controller) = existing {
            if controller.folder().project().is_none() {
                controller.folder().set_project(project);
                controller.restoring().open_layout();
            }
            controller.bring_to_front();
            return controller;
        }
        let controller = WindowController::open_new(cx, mtm, project);
        controller.restoring().open_layout();
        controller
    }

    /// A click on the Dock icon while no window shows: the minimised one used last comes back, or a new one opens where
    /// there is none. Whether AppKit goes on with what it does by itself.
    pub(crate) fn reopen(cx: &Rc<AppContext>, mtm: MainThreadMarker) -> bool {
        let mut windows = cx.windows().all();
        windows.retain(|controller| !controller.is_closed() && !controller.workspace().is_away());
        let open = windows.iter().map(|controller| {
            let minimised = controller.minimised_window();
            Open {
                minimised: minimised.is_some(),
                window: minimised,
                used: controller.ivars().used.get(),
            }
        });
        match reopen(open.collect()) {
            Reopen::BringBack(window) => {
                if let Some(window) = window {
                    window.deminiaturize(None);
                    window.makeKeyAndOrderFront(None);
                }
                false
            }
            Reopen::Leave => true,
            Reopen::OpenNew => {
                WindowController::open(cx, mtm, None);
                true
            }
        }
    }

    /// The window that lies in the Dock, of the tab in front if that is one.
    fn minimised_window(&self) -> Option<Retained<NSWindow>> {
        self.window()
            .into_iter()
            .chain(self.tabs().windows())
            .find(|window| window.isMiniaturized())
    }

    /// A new window for `project`, even if another shows it, as a launch puts back the windows of the last run.
    pub(crate) fn open_new(
        cx: &Rc<AppContext>,
        mtm: MainThreadMarker,
        project: Option<PathBuf>,
    ) -> Retained<WindowController> {
        new_tab_button::install();
        let controller = WindowController::new(cx, mtm, project);
        agent_choices::refresh(controller.context());
        controller.bring_to_front();
        if let Some(tab) = controller.tabs().current() {
            controller.sidebar().fit(
                &tab,
                frame::Kept::of(controller.folder().project().as_deref())
                    .sidebar()
                    .collapsed,
            );
            controller.tabs().sync_tab_bar(&tab);
        }
        crate::window::record::changed();
        controller
    }

    /// A window for `project` that does not show, as a launch puts back a workspace off screen.
    pub(crate) fn open_hidden(
        cx: &Rc<AppContext>,
        mtm: MainThreadMarker,
        project: Option<PathBuf>,
    ) -> Retained<WindowController> {
        new_tab_button::install();
        let controller = WindowController::new(cx, mtm, project);
        agent_choices::refresh(controller.context());
        crate::window::record::changed();
        controller
    }

    /// A window for `project` with its first tab, among the open ones before its folder loads.
    pub(super) fn new(
        cx: &Rc<AppContext>,
        mtm: MainThreadMarker,
        project: Option<PathBuf>,
    ) -> Retained<WindowController> {
        WindowController::build(cx, mtm, project, workspaces::State::default())
    }

    /// The window of the central workspace, which does not show yet, with its fixed tab.
    pub(super) fn new_central(cx: &Rc<AppContext>, mtm: MainThreadMarker) -> Retained<WindowController> {
        WindowController::build(cx, mtm, None, workspaces::State::central())
    }

    fn build(
        cx: &Rc<AppContext>,
        mtm: MainThreadMarker,
        project: Option<PathBuf>,
        workspace: workspaces::State,
    ) -> Retained<WindowController> {
        let ivars = Ivars {
            id: WindowId::new(cx.windows().next_id()),
            used: Cell::new(0),
            context: Rc::clone(cx),
            folder: folder::State::new(project),
            sidebar: sidebar::State::default(),
            inspector: inspector::State::default(),
            documents: documents::State::default(),
            layout: layout::State::default(),
            notice: notice::Notice::default(),
            closing: ide_window_model::closing::Closing::default(),
            ticks: ticks::Ticks::default(),
            workspace,
            welcome: welcome::State::default(),
            accounts: account_menu::AccountMenu::new(cx, mtm),
            commands: commands::Targets::default(),
        };
        let this = Self::alloc(mtm).set_ivars(ivars);
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.sidebar().build();
        let kept = frame::Kept::of(this.folder().project().as_deref());
        let tab = this
            .tabs()
            .new_window(|window| kept.place(window, || frame::corners_beside(cx, window)));
        let sidebar = kept.sidebar();
        this.sidebar().start_with_panel_open();
        if let Some((sidebar, (inspector_shown, inspector))) = kept.widths() {
            this.sidebar().set_saved_panel_width(sidebar);
            this.inspector().set_saved(inspector_shown, inspector);
        }
        if this.workspace().is_central() {
            this.inspector().begin_central(&tab);
        }
        this.tabs().make_current(&tab);
        if this.workspace().is_central() {
            this.sidebar().leave_out_symbols(&activity_bar::hidden());
        }
        this.sidebar()
            .show_panel(sidebar::first_shown(sidebar.panel, &activity_bar::hidden()));
        if !sidebar.open {
            this.sidebar().set_panel_open(false);
        }
        if this.workspace().is_central() {
            this.workspace().open_fixed();
        } else {
            welcome::open(&this);
        }
        // The window's parts reach it by id from the moment they attach to its folder, which `load_project` starts.
        this.context().windows().insert(this.id().get(), this.clone());
        this.folder().load_project();
        this
    }
}
