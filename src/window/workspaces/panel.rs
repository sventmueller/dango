//! The window a workspaces panel belongs to, which answers it through the workspace whose sidebar holds the panel.

use std::path::PathBuf;

use ide_core::settings::{State, remembered};
use ide_ui_common::workspace_host::WorkspaceId;
use ide_ui_workspaces::panel::{Host, RemoteAction, Row};
use objc2::MainThreadOnly;
use objc2::rc::{Retained, Weak};

use crate::window::WindowController;

/// The workspaces panel's way to its window, through the workspace that holds it.
pub(super) struct Owner(pub(super) Weak<WindowController>);

impl Owner {
    /// The workspace `workspace` of the owner's window.
    fn member(&self, workspace: WorkspaceId) -> Option<Retained<WindowController>> {
        self.0.load()?.context().windows().get(workspace.get())
    }
}

impl Host for Owner {
    fn rows(&self) -> Vec<Row> {
        self.0.load().map_or_else(Vec::new, |owner| super::rows(&owner))
    }

    fn show(&self, workspace: WorkspaceId) {
        if let Some(target) = self.member(workspace) {
            super::show(&target);
        } else if let Some(owner) = self.0.load() {
            super::coming::ask(owner.context().workspaces(), workspace);
        }
    }

    fn name(&self, workspace: WorkspaceId) -> Option<String> {
        self.member(workspace).and_then(|target| super::name_of(&target))
    }

    fn rename(&self, workspace: WorkspaceId, name: &str) {
        if let Some(target) = self.member(workspace) {
            super::rename(&target, name);
        }
    }

    fn move_to(&self, workspace: WorkspaceId, index: usize) {
        if let Some(target) = self.member(workspace) {
            super::move_to(&target, index);
        }
    }

    fn remove(&self, workspace: WorkspaceId) {
        if let Some(target) = self.member(workspace) {
            target.remove_workspace();
        }
    }

    fn open(&self, folder: PathBuf) {
        if let Some(owner) = self.0.load() {
            crate::app::open_project_from(owner.context(), owner.mtm(), folder, Some(owner.clone()));
        }
    }

    fn recent_folders(&self) -> Vec<PathBuf> {
        State::load_user().get(&remembered::RECENT_PROJECTS)
    }

    fn open_remote(&self) {
        if let Some(owner) = self.0.load() {
            super::ask_for_machine(&owner);
        }
    }

    fn connection(&self, workspace: WorkspaceId, action: RemoteAction) {
        if let Some(target) = self.member(workspace) {
            super::remote::act(&target, action);
        }
    }
}
