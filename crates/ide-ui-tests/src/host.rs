//! The app as the Tests panel reaches it (E99): its state and the user's trust in a folder; the rest of a workspace it
//! reaches through `ide_ui_common::workspace_host` and `ide_ui_common::workbench`.

use std::path::Path;
use std::rc::Rc;
use std::sync::OnceLock;

use ide_ui_common::registry::Registry;
use objc2::rc::Retained;

use crate::panel::TestsPanel;

/// The Tests panels of every window.
#[derive(Default)]
pub struct State {
    pub(crate) panels: Registry<Retained<TestsPanel>>,
}

/// Whether the tests of a folder of this Mac may run (E22).
pub trait TrustHost {
    /// Whether the user trusts `root`.
    fn is_trusted(&self, root: &Path) -> bool;
}

/// What the Tests panel needs of the app.
pub trait Host: TrustHost {
    /// The Tests panels' state in the running app.
    fn state(&self) -> Rc<State>;
}

static HOST: OnceLock<&'static (dyn Host + Sync)> = OnceLock::new();

/// Makes `host` the app the Tests panel belongs to; once, before the first window opens.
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
        .expect("the app installs its host before the first Tests panel")
}
