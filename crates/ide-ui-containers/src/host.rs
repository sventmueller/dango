//! The app as the Containers panel reaches it (E99): its state, the user's trust in a folder, where the sidebar stands
//! and the tabs a container opens; the rest of a workspace it reaches through `ide_ui_common::workspace_host` and
//! `ide_ui_common::workbench`.

use std::path::Path;
use std::rc::Rc;

use ide_ui_common::registry::Registry;
use ide_ui_common::workbench::Panel;
use ide_ui_common::workspace_host::{Workspace, WorkspaceId};
use objc2::MainThreadMarker;
use objc2::rc::Retained;

use crate::panel::ContainersPanel;

/// The Containers panels of every window.
#[derive(Default)]
pub struct State {
    pub(crate) panels: Registry<Retained<ContainersPanel>>,
}

/// Whether a folder of this Mac may run its Compose files (E22).
pub trait TrustHost {
    fn is_trusted(&self, root: &Path) -> bool;
}

/// Which panel a window's sidebar shows, so a hidden panel reads Docker only once it shows.
pub trait SidebarHost {
    /// The panel the sidebar of `workspace` shows, if it is open.
    fn shown_panel(&self, workspace: WorkspaceId) -> Option<Panel>;
    /// Whether the user hid the activity bar's symbol of `panel` (E80).
    fn symbol_hidden(&self, panel: Panel) -> bool;
}

/// The tabs a container's commands open in a workspace.
pub trait OpenHost {
    /// Runs the shell command `line` in a new terminal tab of `workspace` in `cwd`, titled `title`.
    fn open_passing(&self, workspace: WorkspaceId, cwd: &Path, title: &str, line: String);
    /// Opens `url`, a page a container serves, in the browser tab of `workspace`.
    fn open_page(&self, workspace: WorkspaceId, url: &str);
}

/// What the Containers panel needs of the app.
pub trait Host: TrustHost + SidebarHost + OpenHost {
    fn state(&self) -> Rc<State>;
}

ide_ui_common::host_slot! {
    /// Makes `host` the app the Containers panel belongs to; once, before the first window opens.
    pub fn install(Host);
    pub(crate) fn host() expects "the app installs its host before the first Containers panel";
}

/// Runs `f` with the panel `id`, if its window is still open.
pub(crate) fn with_panel(id: u64, f: impl FnOnce(&ContainersPanel)) {
    if MainThreadMarker::new().is_some() {
        host().state().panels.with(id, f);
    }
}

/// The panel of `window`.
pub(crate) fn of(state: &State, window: Workspace) -> Option<Retained<ContainersPanel>> {
    state.panels.of(window)
}
