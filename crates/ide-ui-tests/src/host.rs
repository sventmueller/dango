//! The app as the Tests panel reaches it (E99): its state and the user's trust in a folder; the rest of a workspace it
//! reaches through `ide_ui_common::workspace_host` and `ide_ui_common::workbench`.

use std::path::Path;
use std::rc::Rc;

use ide_ui_common::registry::Registry;
use ide_ui_common::workspace_host::Workspace;
use objc2::rc::Retained;

use crate::panel::TestsPanel;

/// The Tests panels of every window.
#[derive(Default)]
pub struct State {
    pub(crate) panels: Registry<Retained<TestsPanel>>,
}

/// Whether the tests of a folder of this Mac may run (E22).
pub trait TrustHost {
    fn is_trusted(&self, root: &Path) -> bool;
}

/// What the Tests panel needs of the app.
pub trait Host: TrustHost {
    fn state(&self) -> Rc<State>;
}

ide_ui_common::host_slot! {
    /// Makes `host` the app the Tests panel belongs to; once, before the first window opens.
    pub fn install(Host);
    pub(crate) fn host() expects "the app installs its host before the first Tests panel";
}

/// Runs `f` with the panel `id`, if its window is still open.
pub(crate) fn with_panel(id: u64, f: impl FnOnce(&TestsPanel)) {
    host().state().panels.with(id, f);
}

/// The panel of `window`.
pub(crate) fn of(state: &State, window: Workspace) -> Option<Retained<TestsPanel>> {
    state.panels.of(window)
}
