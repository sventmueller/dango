//! The app as the Automation panel reaches it (E99): its state, the server that runs a window's workspace, and the tabs
//! that a run leads to; the rest of a window it reaches through `ide_ui_common`.

use std::cell::RefCell;
use std::collections::BTreeMap;

use ide_automations::Run;
use ide_automations::wire::{AutomationList, Call, ProjectOrders, RunList};
use ide_core::explain::Explained;
use ide_ui_common::registry::Registry;
use ide_ui_common::workspace_host::{Workspace, WorkspaceId};
use objc2::rc::{Retained, Weak};

use crate::model::Draft;
use crate::panel::AutomationPanel;
use crate::tab::AutomationTab;

/// The Automation panels and tabs of every window.
#[derive(Default)]
pub struct State {
    pub(crate) panels: Registry<Retained<AutomationPanel>>,
    pub(crate) tabs: Registry<Weak<AutomationTab>>,
    /// What the user changed in a tab and did not save yet, by the automation's id, for as long as the app runs.
    pub(crate) drafts: RefCell<BTreeMap<String, Draft>>,
}

/// The workspace of a window on the server that runs its automations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The added server's key; none for this Mac's.
    pub server: Option<String>,
    pub workspace: String,
}

/// What a server answers.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    List(AutomationList),
    Runs(RunList),
    Run(Run),
    Project(ProjectOrders),
}

/// Hears a server's answer, or why there is none.
pub type Then = Box<dyn FnOnce(Result<Answer, Explained>)>;

/// The servers that run automations.
pub trait ServerHost {
    /// Where `workspace` is listed; none while its server does not know it.
    fn place(&self, workspace: WorkspaceId) -> Option<Place>;
    /// Why the server of `place` keeps no automations; none where it does or is not reached yet.
    fn refuses(&self, place: &Place) -> Option<String>;
    /// Asks the server off the main thread.
    fn ask(&self, place: &Place, call: Call, then: Then);
}

/// What a run leads to in its window.
pub trait OpenHost {
    /// Shows the tab the server knows as `tab`; whether `workspace` has it.
    fn show_tab(&self, workspace: WorkspaceId, tab: &str) -> bool;
    /// Shows the tab of the order `order`; whether it opened.
    fn show_order(&self, workspace: WorkspaceId, order: &str) -> bool;
    /// Opens the page `url` in the browser tab of `workspace`.
    fn show_page(&self, workspace: WorkspaceId, url: &str);
}

/// What the Automation panel needs of the app.
pub trait Host: ServerHost + OpenHost {}

ide_ui_common::host_slot! {
    /// Makes `host` the app the Automation panel belongs to; once, before the first window opens.
    pub fn install(Host);
    pub(crate) fn host() expects "the app installs its host before the first Automation panel";
}

pub(crate) fn of(state: &State, window: Workspace) -> Option<Retained<AutomationPanel>> {
    state.panels.of(window)
}

/// Has every panel and tab read its server's list again, after one of them changed it.
pub(crate) fn changed(state: &State) {
    for panel in state.panels.all() {
        panel.read_all();
    }
    for tab in state.tabs.live() {
        tab.read();
    }
}
