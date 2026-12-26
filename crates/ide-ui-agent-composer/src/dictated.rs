//! A composer outside the agent tabs as a dictation into it sees it.

use ide_ui_common::workspace_host::{Notices, Workspace, WorkspaceId};

use crate::host::DictatedField;

/// A composer outside the agent tabs, in the workspace if it has one; it closes with its view and its owner sends it.
pub struct PlainField(pub Option<WorkspaceId>);

impl DictatedField for PlainField {
    fn notice(&self, text: &str) -> bool {
        (self.0.and_then(Workspace::open))
            .inspect(|workspace| workspace.show_notice(text))
            .is_some()
    }

    fn is_open(&self) -> bool {
        false
    }

    fn changed(&self) {}

    fn send(&self) {}
}
