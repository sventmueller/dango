//! The self-test's hooks of `host.rs`.

use ide_ui_common::workspace_host::AsWorkspace;
use objc2::rc::Retained;

use crate::panel::GitPanel;

/// The Git panel of `controller`'s workspace.
pub(crate) fn of(controller: &(impl AsWorkspace + ?Sized)) -> Option<Retained<GitPanel>> {
    super::host().state().panels.of(controller.as_workspace())
}
