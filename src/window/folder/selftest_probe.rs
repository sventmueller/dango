//! What the self-test reads from and does with the folder of a window, its tree, search and Open Quickly, kept out of
//! the production code.

use super::*;

pub(crate) use super::lifecycle::selftest_probe::*;

/// The project search of the files panel.
pub(crate) fn search_panel(controller: &WindowController) -> Option<Retained<SearchPanel>> {
    controller.ivars().folder.search.borrow().clone()
}

/// Runs `f` with the folder's tree, if the window shows a folder.
pub(in crate::window) fn with_file_tree<T>(controller: &WindowController, f: impl FnOnce(&FileTree) -> T) -> Option<T> {
    controller.ivars().folder.files.borrow().as_ref().map(f)
}

/// The outline view of the folder tree.
pub(in crate::window) fn file_tree_view(
    controller: &WindowController,
) -> Option<Retained<objc2_app_kit::NSOutlineView>> {
    controller
        .ivars()
        .folder
        .files
        .borrow()
        .as_ref()
        .and_then(FileTree::outline)
}

pub(crate) fn tree_rows(controller: &WindowController) -> isize {
    controller
        .ivars()
        .folder
        .files
        .borrow()
        .as_ref()
        .map_or(0, ide_ui_files::probe::tree_rows)
}

/// Opens Open Quickly with `query` typed into it.
pub(crate) fn quick_open_with(controller: &WindowController, query: &str) {
    controller.folder().show_quick_open("");
    if let Some(panel) = controller.ivars().folder.quick_open.borrow().as_ref() {
        panel.type_query(query);
    }
}

pub(crate) fn close_quick_open(controller: &WindowController) {
    if let Some(panel) = controller.ivars().folder.quick_open.borrow().as_ref() {
        panel.close();
    }
}

/// What Open Quickly says in place of rows, if anything.
pub(crate) fn quick_open_status(controller: &WindowController) -> Option<String> {
    controller
        .ivars()
        .folder
        .quick_open
        .borrow()
        .as_ref()
        .and_then(|p| p.status())
}

/// Opens row `row` of Open Quickly as Return does.
pub(crate) fn quick_open_row(controller: &WindowController, row: usize) {
    let panel = controller.ivars().folder.quick_open.borrow().clone();
    if let Some(panel) = panel {
        panel.open_row(row);
    }
}

pub(crate) fn quick_open_hits(controller: &WindowController) -> Vec<String> {
    controller
        .ivars()
        .folder
        .quick_open
        .borrow()
        .as_ref()
        .map(|p| p.hits())
        .unwrap_or_default()
}

/// Selects the row of `path` in the folder tree, as a click on it does.
pub(crate) fn select_in_tree(controller: &WindowController, path: &Path) {
    let files = controller.ivars().folder.files.borrow();
    if let Some(files) = files.as_ref() {
        ide_ui_files::probe::select(files, path);
    }
}

/// Clicks the row of `path` in the folder tree, twice for a double click.
pub(crate) fn click_in_tree(controller: &WindowController, path: &Path, double: bool) {
    let files = controller.ivars().folder.files.borrow();
    if let Some(files) = files.as_ref() {
        ide_ui_files::probe::click_row(files, path, double);
    }
}
