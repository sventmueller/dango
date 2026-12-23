//! The debugger of a remote workspace (E216): the panel and the breakpoints stay here, the adapter and the program
//! run on the server once the user let the workspace run programs there (E209), in place of trusting the folder,
//! which a copy never is.

use std::sync::Arc;

use ide_ui_common::workspace_host::Trust;

use super::panel::DebugPanel;

/// Where the sessions of a panel run: on this Mac, or on the server of its remote workspace.
pub(crate) struct Place<'a>(&'a DebugPanel);

impl<'a> Place<'a> {
    pub(crate) fn of(panel: &'a DebugPanel) -> Place<'a> {
        Place(panel)
    }

    /// The server of the panel's remote workspace; `None` for a folder of this Mac.
    pub(crate) fn server(&self) -> Option<Arc<dyn ide_dap::There>> {
        crate::host::host().server(self.0.root())
    }

    pub(crate) fn is_remote(&self) -> bool {
        crate::host::host().runs_there(self.0.root()).is_some()
    }

    /// Whether sessions may start: in a folder the user trusts, or in a remote workspace that may run programs on its
    /// server.
    pub(crate) fn allowed(&self) -> bool {
        match crate::host::host().runs_there(self.0.root()) {
            Some(runs) => runs,
            None => self.0.controller().is_some_and(|c| c.is_trusted()),
        }
    }

    /// Asks for what lets sessions start: trust in the folder, or the yes to running programs on the server.
    pub(crate) fn ask_to_allow(&self) {
        if self.is_remote() {
            crate::host::host().ask_run_there(self.0.root());
        } else if let Some(controller) = self.0.controller() {
            controller.ask_trust_again();
        }
    }

    /// A session of a remote workspace ended: what it ran there may have changed the files the copy follows.
    pub(crate) fn ended_there(&self) {
        if self.is_remote() {
            crate::host::host().ran_there(self.0.root());
        }
    }
}

impl DebugPanel {
    /// The user wants sessions to start here: asks for what lets them.
    pub(crate) fn ask_to_allow(&self) {
        Place::of(self).ask_to_allow();
    }
}
