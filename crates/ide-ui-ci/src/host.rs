//! The app as the CI panel reaches it (E99): its state, where the sidebar stands, the CI settings, the Leitstand that
//! takes an issue as an order and the browser tab; the rest of a workspace it reaches through
//! `ide_ui_common::workspace_host` and `ide_ui_common::workbench`.

use std::path::Path;
use std::rc::Rc;

use ide_ui_common::workbench::Panel;
use ide_ui_common::workspace_host::WorkspaceId;
use objc2::MainThreadMarker;

use crate::panel::State;

/// Which panel a window's sidebar shows, so a panel whose symbol the user hid reads only once it shows.
pub trait SidebarHost {
    /// The panel the sidebar of `workspace` shows, if it is open.
    fn shown_panel(&self, workspace: WorkspaceId) -> Option<Panel>;
    /// Whether the user hid the activity bar's symbol of `panel`.
    fn symbol_hidden(&self, panel: Panel) -> bool;
}

/// The CI settings, which only the user sets.
pub trait SettingsHost {
    fn show_settings(&self, mtm: MainThreadMarker);
    /// The CI settings changed here, so the settings window and every panel follow.
    fn settings_changed(&self);
}

/// The Leitstand, which takes an issue as a work order.
pub trait OrdersHost {
    fn has_leitstand(&self, root: &Path) -> bool;
    /// Opens the sheet "Neuer Auftrag" in `workspace`, filled in from an issue.
    fn new_order_from_issue(&self, workspace: WorkspaceId, prefill: ide_ui_factory::model::draft::Prefill);
}

pub trait BrowserHost {
    fn open_tab(&self, workspace: WorkspaceId, url: &str);
}

/// What the CI panel needs of the app.
pub trait Host: SidebarHost + SettingsHost + OrdersHost + BrowserHost {
    /// The CI panels of the running app, for the self-test, which knows only windows.
    fn state(&self) -> Rc<State>;
}

ide_ui_common::host_slot! {
    /// Makes `host` the app the CI panel belongs to; once, before the first window opens.
    pub fn install(Host);
    pub(crate) fn host() expects "the app installs its host before the first CI panel";
}
