//! Whether the user would miss what happens in an agent tab, and the notification that tells them; the app posts it
//! through `SessionEventsHost::post_notice`.

#[cfg(feature = "selftest")]
use std::sync::atomic::{AtomicUsize, Ordering};

use ide_ui_common::workspace_host::Workspace;
use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;

#[cfg(feature = "selftest")]
static POSTED: AtomicUsize = AtomicUsize::new(0);

/// Whether the user would miss what happens in a tab that is `shown` now.
pub(crate) fn user_looks_elsewhere(shown: bool) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    !NSApplication::sharedApplication(mtm).isActive() || !shown
}

/// Tells the user that the tab `key` of `workspace` finished or waits, titled `title`.
pub(crate) fn post(workspace: &Workspace, key: &str, title: &str, body: &str) {
    #[cfg(feature = "selftest")]
    POSTED.fetch_add(1, Ordering::Relaxed);
    crate::host::host().post_notice(workspace.id(), key, title, body);
}

/// How many notifications the agent tabs posted.
#[cfg(feature = "selftest")]
pub(crate) fn posted() -> usize {
    POSTED.load(Ordering::Relaxed)
}
