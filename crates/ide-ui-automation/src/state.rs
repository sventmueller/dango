//! What the crate keeps for every window: its panels, its tabs and the target of its menu command.

use std::cell::OnceCell;
use std::rc::Rc;

use ide_ui_common::registry::Registry;
use ide_ui_common::workspace_host::Workspace;
use objc2::rc::Retained;
use objc2::runtime::NSObject;

use crate::panel::AutomationPanel;
use crate::tab::OpenTabs;

/// The Automation panels and tabs of every window.
#[derive(Default)]
pub struct State {
    pub(crate) panels: Registry<Retained<AutomationPanel>>,
    pub(crate) tabs: Rc<OpenTabs>,
    pub(crate) commands: OnceCell<Retained<NSObject>>,
}

impl State {
    pub(crate) fn panel_of(&self, window: Workspace) -> Option<Retained<AutomationPanel>> {
        self.panels.of(window)
    }
}
