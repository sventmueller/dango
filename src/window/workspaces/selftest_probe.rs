//! What the self-test reads from and does with the workspaces, kept out of their production code.

#[allow(
    unused_imports,
    reason = "the parts moved here use only some of their module's names"
)]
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

impl WindowController {
    /// The folders of the window's group in its order, and the one that shows.
    pub(crate) fn workspace_folders(&self) -> (Vec<Option<PathBuf>>, Option<PathBuf>) {
        let cx = self.context();
        let group = cx.workspaces().of(self.id());
        let folders = group
            .ids()
            .into_iter()
            .map(|id| cx.windows().get(id).and_then(|w| w.project()))
            .collect();
        let shown = group
            .selected()
            .and_then(|id| cx.windows().get(id))
            .and_then(|w| w.project());
        (folders, shown)
    }

    /// How many of the window's tab windows are on screen.
    pub(crate) fn windows_on_screen(&self) -> usize {
        self.open_tabs().iter().filter(|tab| tab.window.isVisible()).count()
    }

    /// Whether the window's tabs are listed in the Window menu.
    pub(crate) fn listed_in_window_menu(&self) -> bool {
        self.open_tabs()
            .iter()
            .any(|tab| !tab.window.isExcludedFromWindowsMenu())
    }

    /// The window's place on screen.
    pub(crate) fn screen_frame(&self) -> Option<objc2_foundation::NSRect> {
        self.window().map(|window| window.frame())
    }

    /// Closes the window of the tab in front as a tab's own close button does, which no click on the window's tells.
    pub(crate) fn close_front_tab_window(&self) {
        if let Some(window) = self.window() {
            window.performClose(None);
        }
    }

    /// Closes the window of the tab in front at once, without asking it, as AppKit may when a tab goes.
    pub(crate) fn drop_front_tab_window(&self) {
        if let Some(window) = self.window() {
            window.close();
        }
    }

    /// Lets the workspace `target` wait for full screen to end, as a switch in full screen does.
    pub(crate) fn switch_after_full_screen(&self, target: &WindowController) {
        self.ivars().workspace.after_full_screen.set(Some(target.id()));
    }
}

/// The title and the second line of the title bar of every tab of `controller`'s window.
pub(crate) fn title_bars(controller: &WindowController) -> Vec<(String, String)> {
    controller
        .open_tabs()
        .iter()
        .map(|tab| (tab.window.title().to_string(), tab.window.subtitle().to_string()))
        .collect()
}
