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

pub(crate) fn windows_on_screen(controller: &WindowController) -> usize {
    let tabs = controller.tabs().all();
    tabs.iter().filter(|tab| tab.window().isVisible()).count()
}

pub(crate) fn listed_in_window_menu(controller: &WindowController) -> bool {
    let tabs = controller.tabs().all();
    tabs.iter().any(|tab| !tab.window().isExcludedFromWindowsMenu())
}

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
        .tabs()
        .all()
        .iter()
        .map(|tab| (tab.window().title().to_string(), tab.window().subtitle().to_string()))
        .collect()
}

/// What `controller`'s workspaces panel asks of the app, as the panel's own menus reach it.
pub(crate) fn panel_host(controller: &WindowController) -> impl ide_ui_workspaces::panel::Host {
    panel::Owner(objc2::rc::Weak::from(controller))
}

/// The central workspace of `controller`'s window, once the user showed it there.
pub(crate) fn central_window(controller: &WindowController) -> Option<Retained<WindowController>> {
    central::central_of(controller)
}

/// The central workspace's fixed tab in `controller`'s window, and what it shows.
pub(crate) fn fixed_tab(
    controller: &WindowController,
) -> Option<(crate::window::TabId, Retained<objc2_app_kit::NSView>)> {
    let documents = central::central_of(controller)?.tabs().documents().into_iter();
    let mut fixed = documents.filter(|document| document.kind == ide_ui_common::workspace_host::TabKind::Overview);
    fixed.next().map(|document| (document.id, document.view.clone()))
}

/// The conversation of the central workspace in `controller`'s window.
pub(crate) fn hub_of(controller: &WindowController) -> Option<Retained<objc2_app_kit::NSView>> {
    fixed_tab(controller).map(|(_, view)| view)
}

/// The overview in the sidebar of the workspace that shows in `controller`'s window, while its panel shows there.
pub(crate) fn overview_of(controller: &WindowController) -> Option<Retained<objc2_app_kit::NSView>> {
    let shown = super::members(controller)
        .into_iter()
        .find(|member| !member.workspace().is_away())?;
    shown.workspace().shown_overview()
}

/// The automations in the inspector of the central workspace in `controller`'s window.
pub(crate) fn automations_of(controller: &WindowController) -> Option<Retained<objc2_app_kit::NSView>> {
    crate::window::inspector::selftest_probe::content(&*central::central_of(controller)?)
}

/// Whether the user writes in a text of `controller`'s window.
pub(crate) fn writes(controller: &WindowController) -> bool {
    let focused = controller.window().and_then(|window| window.firstResponder());
    focused.is_some_and(|focused| focused.downcast_ref::<objc2_app_kit::NSTextView>().is_some())
}
