//! The open windows as the rest of the app reaches them: by id for answers from other threads, by folder, the one in
//! front, and what all of them are told when files, settings or the session change.

use ide_ui_common::workspace_host::WindowId;
use std::path::{Path, PathBuf};

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSWindow;

use super::{Panel, WindowController, activity_bar, frame, layout};
use crate::util::main_soon;
use crate::window::AppContext;
use ide_ui_files::Listing;

/// The window controller with `id` until it is dropped from the open windows, which happens once AppKit is done
/// closing its window, as a weak reference to it would load until then.
pub(crate) fn by_id(id: WindowId) -> Option<Retained<WindowController>> {
    crate::window::try_app()?.windows().get(id.get())
}

/// Runs `f` with the controller of the window with `id` once the main queue gets to it, unless the window closed
/// in the meantime; the way back for answers from other threads (Review C11).
pub(crate) fn deliver(id: WindowId, f: impl FnOnce(&WindowController) + Send + 'static) {
    main_soon(move || {
        if let Some(controller) = crate::window::app().windows().get(id.get()) {
            f(&controller);
        }
    });
}

/// Shows the folders the tree of `root` read in the windows that have it open.
pub(crate) fn tree_listed(root: &Path, listings: &[Listing]) {
    for window in crate::window::app().windows().all() {
        window.folder().tree_listed(root, listings);
    }
}

/// Hides the symbol of `panel` in every window's activity bar, or shows it again, and remembers that; the last symbol
/// that shows stays.
pub(crate) fn toggle_activity_symbol(cx: &AppContext, panel: Panel) {
    if panel == Panel::Problems {
        return;
    }
    let mut hidden = activity_bar::hidden();
    if panel == Panel::Workspaces {
        return super::workspaces::set_enabled(cx, hidden.contains(&panel));
    }
    if hidden.contains(&panel) {
        hidden.retain(|p| *p != panel);
    } else if activity_bar::may_hide(panel, &hidden) {
        hidden.push(panel);
    } else {
        return;
    }
    activity_bar::store_hidden(&hidden);
    for window in cx.windows().all() {
        window.sidebar().leave_out_symbols(&hidden);
        if !hidden.contains(&Panel::Ci) {
            window.folder().came_into_view(Panel::Ci);
        }
    }
}

/// Lets the tree of every window list what Git ignores and the system hides, or leave it out again.
pub(crate) fn show_ignored_files(cx: &AppContext, on: bool) {
    for window in cx.windows().all() {
        window.folder().show_ignored_files(on);
    }
}

/// Hands quick-open hits to the window whose folder is `root`.
pub(super) fn quick_open_answered(root: &Path, asked: u64, hits: Vec<ide_project::Hit>) {
    for window in crate::window::app().windows().all() {
        if let Some(panel) = window.folder().quick_open_panel()
            && panel.root() == root
        {
            panel.answered(asked, hits);
            return;
        }
    }
}

/// Saves the window tabs of every window for its folder, and where the window is, as the app quits.
pub(crate) fn save_layouts(cx: &AppContext) {
    for window in cx.windows().all() {
        if !window.is_closed() {
            layout::save(&window);
            frame::save(&window);
        }
    }
}

/// The folders open in windows, front to back.
pub(crate) fn open_projects(cx: &AppContext) -> Vec<PathBuf> {
    cx.windows().all().iter().filter_map(|w| w.folder().project()).collect()
}

/// The project window in front: the main window, else the first on screen.
pub(crate) fn frontmost(mtm: MainThreadMarker) -> Option<Retained<WindowController>> {
    frontmost_in(&AppContext::get(mtm), mtm)
}

/// `frontmost` among the windows of `cx`.
pub(crate) fn frontmost_in(cx: &AppContext, mtm: MainThreadMarker) -> Option<Retained<WindowController>> {
    let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
    let mut controllers = cx.windows().all();
    controllers.retain(|w| !w.is_closed());
    let mut order: Vec<Retained<NSWindow>> = app.mainWindow().into_iter().collect();
    order.extend(app.orderedWindows().iter());
    order
        .iter()
        .find_map(|window| controllers.iter().find(|c| c.tabs().owns(window)).cloned())
}

pub(crate) fn for_project(root: &Path) -> Option<Retained<WindowController>> {
    crate::window::app()
        .windows()
        .find(|w| w.folder().project_root().as_deref() == Some(root))
}

/// What each open window shows, in the order they opened, for the next launch; the workspaces of a group follow one
/// another in its order, each with its group's place among the groups (E202).
pub(crate) fn records(cx: &AppContext) -> Vec<ide_window_model::record::WindowRecord> {
    let open: Vec<Retained<WindowController>> = cx.windows().all().into_iter().filter(|w| !w.is_closed()).collect();
    let groups = cx.workspaces().all();
    let mut placed: Vec<u64> = Vec::with_capacity(open.len());
    let mut records = Vec::with_capacity(open.len());
    for window in &open {
        let id = window.id().get();
        if placed.contains(&id) {
            continue;
        }
        let Some(index) = groups.iter().position(|group| group.contains(id)) else {
            placed.push(id);
            let mut record = layout::record(window);
            record.name = cx.workspaces().of(window.id()).name(id);
            records.push(record);
            continue;
        };
        let group = &groups[index];
        for member in group.members() {
            if let Some(controller) = open.iter().find(|w| w.id().get() == member.id()) {
                placed.push(member.id());
                let mut record = layout::record(controller);
                record.group = Some(index);
                record.name = member.name();
                record.shown = group.selected() == Some(member.id());
                records.push(record);
            }
        }
    }
    records
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
