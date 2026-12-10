//! The app as the Containers panel reaches it (E99): its state, the user's trust in a folder, where the sidebar stands
//! and the tabs a container opens; the rest of a workspace it reaches through `ide_ui_common::workspace_host` and
//! `ide_ui_common::workbench`.

use std::path::Path;
use std::rc::Rc;
use std::sync::OnceLock;

use ide_ui_common::registry::Registry;
use ide_ui_common::workbench::Panel;
use ide_ui_common::workspace_host::WorkspaceId;
use objc2::rc::Retained;

use crate::panel::ContainersPanel;

/// The Containers panels of every window.
#[derive(Default)]
pub struct State {
    pub(crate) panels: Registry<Retained<ContainersPanel>>,
}

/// Whether a folder of this Mac may run its Compose files (E22).
pub trait TrustHost {
    /// Whether the user trusts `root`.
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
    /// The Containers panels' state in the running app.
    fn state(&self) -> Rc<State>;
}

static HOST: OnceLock<&'static (dyn Host + Sync)> = OnceLock::new();

/// Makes `host` the app the Containers panel belongs to; once, before the first window opens.
pub fn install(host: &'static (dyn Host + Sync)) {
    let _ = HOST.set(host);
}

#[expect(
    clippy::expect_used,
    reason = "the app installs its host at startup, before any view of this crate exists"
)]
pub(crate) fn host() -> &'static (dyn Host + Sync) {
    *HOST
        .get()
        .expect("the app installs its host before the first Containers panel")
}
