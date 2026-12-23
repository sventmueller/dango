//! What the scenarios share about the windows of their folders: finding, opening and drawing them.

use std::path::Path;

use objc2::MainThreadMarker;
use objc2::rc::Retained;

use super::{wait_drawn, wait_windows_drawn, window_of};
use crate::window::{TabId, WindowController};

/// `wait_drawn` for the window of `root`, or `then` at once when it has none.
pub(crate) fn window_drawn(root: &Path, then: impl FnOnce() + 'static) {
    match window_of(root).and_then(|controller| controller.window()) {
        Some(window) => wait_drawn(&window, then),
        None => then(),
    }
}

/// The window of `root`, or none after ending `scenario` with that.
pub(crate) fn window_or_give_up(scenario: &'static str, root: &Path) -> Option<Retained<WindowController>> {
    let controller = crate::probe::open_windows()
        .into_iter()
        .find(|w| w.folder().project().as_deref() == Some(root));
    if controller.is_none() {
        super::super::give_up_saying(scenario, "the folder gets its window", root.display().to_string());
    }
    controller
}

/// Opens `folder` as the app does from Finder or the recent folders.
pub(crate) fn open_folder(folder: &Path) {
    if let Some(mtm) = MainThreadMarker::new() {
        crate::app::open_project(&crate::context::app(), mtm, folder.to_path_buf());
    }
}

/// Whether the workspace of `controller` is in front and has a window on screen.
pub(crate) fn on_screen(controller: &WindowController) -> bool {
    !controller.workspace().is_away() && crate::probe::windows_on_screen(controller) > 0
}

/// The window of the remote workspace.
pub(crate) fn remote_window() -> Option<Retained<WindowController>> {
    crate::probe::open_windows()
        .into_iter()
        .find(|w| crate::window::remote_of(w).is_some())
}

/// Ends the sheet on the window of `controller`, if one shows.
pub(crate) fn end_sheets(controller: &WindowController) {
    if let Some(window) = controller.window()
        && let Some(sheet) = window.attachedSheet()
    {
        window.endSheet(&sheet);
    }
}

/// Runs `then` once every window drew what the step attached and the freed pages went back, which
/// `ide_core::memory` otherwise does two seconds after a release.
pub(crate) fn drawn_and_given_back(then: impl FnOnce() + 'static) {
    wait_windows_drawn(move || {
        ide_core::memory::give_back_now();
        then();
    });
}

/// The tab of `controller` that shows the file `name` of `root`.
pub(crate) fn tab_of_file(controller: &WindowController, root: &Path, name: &str) -> Option<TabId> {
    controller.tabs().with_key(&root.join(name).to_string_lossy())
}

/// The rows the folder tree of the window of `root` lists, none without a window.
pub(crate) fn tree_rows_of(root: &Path) -> isize {
    crate::window::for_project(root).map_or(0, |c| crate::probe::tree_rows(&c))
}
