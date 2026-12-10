//! The app as the CI panel reaches it (E99): its state, where the sidebar stands, the CI settings, the Leitstand that
//! takes an issue as an order and the browser tab; the rest of a workspace it reaches through
//! `ide_ui_common::workspace_host` and `ide_ui_common::workbench`.

use std::path::Path;
use std::rc::Rc;
use std::sync::OnceLock;

use ide_ui_common::registry::{Registry, Serial};
use ide_ui_common::workbench::Panel;
use ide_ui_common::workspace_host::WorkspaceId;
use objc2::MainThreadMarker;
use objc2::rc::{Retained, Weak};

use crate::log_tab::LogTab;
use crate::panel::CiPanel;

/// The CI panels and log tabs of every window.
#[derive(Default)]
pub struct State {
    pub(crate) panels: Registry<Retained<CiPanel>>,
    pub(crate) log_tabs: Registry<Weak<LogTab>>,
    /// What the self-test would have opened in the browser or put on the pasteboard, which belong to the user.
    #[cfg(feature = "selftest")]
    pub(crate) noted: std::cell::RefCell<Vec<String>>,
    pub(crate) logins: Serial,
}

/// Which panel a window's sidebar shows, so a panel whose symbol the user hid reads only once it shows (E80).
pub trait SidebarHost {
    /// The panel the sidebar of `workspace` shows, if it is open.
    fn shown_panel(&self, workspace: WorkspaceId) -> Option<Panel>;
    /// Whether the user hid the activity bar's symbol of `panel`.
    fn symbol_hidden(&self, panel: Panel) -> bool;
}

/// The CI settings, which only the user sets (E12).
pub trait SettingsHost {
    /// Shows the CI page of the settings.
    fn show_settings(&self, mtm: MainThreadMarker);
    /// The CI settings changed here, so the settings window and every panel follow.
    fn settings_changed(&self);
}

/// The Leitstand, which takes an issue as a work order (E176).
pub trait OrdersHost {
    /// Whether the folder `root` has a Leitstand that takes orders.
    fn has_leitstand(&self, root: &Path) -> bool;
    /// Opens the sheet "Neuer Auftrag" in `workspace`, filled in from an issue.
    fn new_order_from_issue(&self, workspace: WorkspaceId, prefill: ide_ui_factory::model::draft::Prefill);
}

/// The browser tab of a workspace.
pub trait BrowserHost {
    /// Opens `url` in a browser tab of `workspace`.
    fn open_tab(&self, workspace: WorkspaceId, url: &str);
}

/// What the CI panel needs of the app.
pub trait Host: SidebarHost + SettingsHost + OrdersHost + BrowserHost {
    /// The CI panels' state in the running app.
    fn state(&self) -> Rc<State>;
}

static HOST: OnceLock<&'static (dyn Host + Sync)> = OnceLock::new();

/// Makes `host` the app the CI panel belongs to; once, before the first window opens.
pub fn install(host: &'static (dyn Host + Sync)) {
    let _ = HOST.set(host);
}

#[expect(
    clippy::expect_used,
    reason = "the app installs its host at startup, before any view of this crate exists"
)]
pub(crate) fn host() -> &'static (dyn Host + Sync) {
    *HOST.get().expect("the app installs its host before the first CI panel")
}
