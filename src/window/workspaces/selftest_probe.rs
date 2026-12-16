//! What the self-test reads from and does with the workspaces, kept out of their production code.

use super::*;

impl Groups {
    /// Keeps what an agent tab's notification said.
    pub(crate) fn note_notice(&self, message: ide_ui_common::notify::Message) {
        self.notices.borrow_mut().push(message);
    }

    /// What the agent tabs' notifications said, oldest first.
    pub(crate) fn notices(&self) -> Vec<ide_ui_common::notify::Message> {
        self.notices.borrow().clone()
    }
}

/// The folders of the window's group in its order, and the one that shows.
pub(crate) fn workspace_folders(controller: &WindowController) -> (Vec<Option<PathBuf>>, Option<PathBuf>) {
    let cx = controller.context();
    let group = cx.workspaces().of(controller.id());
    let folders = group
        .ids()
        .into_iter()
        .map(|id| cx.windows().get(id).and_then(|w| w.folder().project()))
        .collect();
    let shown = group
        .selected()
        .and_then(|id| cx.windows().get(id))
        .and_then(|w| w.folder().project());
    (folders, shown)
}

/// How many of the window's tab windows are on screen.
pub(crate) fn windows_on_screen(controller: &WindowController) -> usize {
    controller
        .open_tabs()
        .iter()
        .filter(|tab| tab.window().isVisible())
        .count()
}

/// Whether the window's tabs are listed in the Window menu.
pub(crate) fn listed_in_window_menu(controller: &WindowController) -> bool {
    controller
        .open_tabs()
        .iter()
        .any(|tab| !tab.window().isExcludedFromWindowsMenu())
}

/// The window's place on screen.
pub(crate) fn screen_frame(controller: &WindowController) -> Option<objc2_foundation::NSRect> {
    controller.window().map(|window| window.frame())
}

/// Closes the window of the tab in front as a tab's own close button does, which no click on the window's tells.
pub(crate) fn close_front_tab_window(controller: &WindowController) {
    if let Some(window) = controller.window() {
        window.performClose(None);
    }
}

/// Closes the window of the tab in front at once, without asking it, as AppKit may when a tab goes.
pub(crate) fn drop_front_tab_window(controller: &WindowController) {
    if let Some(window) = controller.window() {
        window.close();
    }
}

/// The title and the second line of the title bar of every tab of `controller`'s window.
pub(crate) fn title_bars(controller: &WindowController) -> Vec<(String, String)> {
    controller
        .open_tabs()
        .iter()
        .map(|tab| (tab.window().title().to_string(), tab.window().subtitle().to_string()))
        .collect()
}

/// What `controller`'s workspaces panel asks of the app, as the panel's own menus reach it.
pub(crate) fn panel_host(controller: &WindowController) -> impl ide_ui_workspaces::panel::Host {
    panel::Owner(objc2::rc::Weak::from(controller))
}
