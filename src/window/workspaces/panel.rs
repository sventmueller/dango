//! The window a workspaces panel belongs to, which answers it through the workspace whose sidebar holds the panel.

use std::path::PathBuf;

use ide_core::settings::{State, remembered};
use ide_ui_common::workspace_host::WorkspaceId;
use ide_ui_workspaces::model::PinnedRow;
use ide_ui_workspaces::panel::{OpenHost, RemoteAction, Row, RowsHost, ServersHost, WorkspacesHost};
use objc2::rc::{Retained, Weak};

use crate::window::WindowController;

/// The workspaces panel's way to its window, through the workspace that holds it.
pub(super) struct Owner(pub(super) Weak<WindowController>);

impl Owner {
    fn member(&self, workspace: WorkspaceId) -> Option<Retained<WindowController>> {
        self.0.load()?.context().windows().get(workspace.get())
    }

    fn unopened(&self, workspace: WorkspaceId) -> Option<ide_wire::WorkspaceEntry> {
        self.0.load()?.context().server_workspaces().of_row(workspace.get())
    }
}

impl RowsHost for Owner {
    fn pinned(&self) -> Option<PinnedRow> {
        let owner = self.0.load()?;
        Some(PinnedRow {
            shown: super::central::is_shown(&owner),
            ..owner.context().central().pinned()?
        })
    }

    fn rows(&self) -> Vec<Row> {
        self.0.load().map_or_else(Vec::new, |owner| super::rows(&owner))
    }

    fn sections(&self) -> Vec<ide_ui_workspaces::panel::Section> {
        match self.0.load() {
            Some(owner) if super::is_main_group(&owner) => super::listed::sections(&owner),
            _ => Vec::new(),
        }
    }
}

impl WorkspacesHost for Owner {
    fn show_pinned(&self) {
        if let Some(owner) = self.0.load() {
            super::show_central(&owner);
        }
    }

    fn show(&self, workspace: WorkspaceId) {
        if let Some(target) = self.member(workspace) {
            super::show(&target);
        } else if let Some(owner) = self.0.load()
            && !super::listed::show(&owner, workspace)
        {
            super::coming::ask(owner.context().workspaces(), workspace);
        }
    }

    fn name(&self, workspace: WorkspaceId) -> Option<String> {
        if let Some(entry) = self.unopened(workspace) {
            return Some(entry.name);
        }
        self.member(workspace).and_then(|target| super::name_of(&target))
    }

    fn rename(&self, workspace: WorkspaceId, name: &str) {
        if let Some(target) = self.member(workspace) {
            super::rename(&target, name);
        } else if let (Some(owner), Some(entry)) = (self.0.load(), self.unopened(workspace)) {
            let cx = owner.context();
            cx.beyond().workspaces.rename(cx, &entry.id, name);
        }
    }

    fn double_click_renames(&self) -> bool {
        ide_core::settings::Settings::load_user().get(&ide_ui_settings::keys::RENAME_ON_DOUBLE_CLICK)
    }

    fn move_to(&self, workspace: WorkspaceId, index: usize) {
        if let Some(target) = self.member(workspace) {
            super::move_to(&target, index);
        }
    }

    fn remove(&self, workspace: WorkspaceId) {
        let Some(owner) = self.0.load() else { return };
        let cx = owner.context();
        if let Some(target) = self.member(workspace) {
            target.workspace().remove();
        } else if let Some(entry) = self.unopened(workspace) {
            cx.beyond().workspaces.remove(cx, None, entry.id);
        } else if let Some((server, entry)) = super::listed::server_row(&owner, workspace) {
            cx.beyond().workspaces.remove(cx, Some(server), entry.id);
        }
    }

    fn connection(&self, workspace: WorkspaceId, action: RemoteAction) {
        if let Some(target) = self.member(workspace) {
            super::remote::act(&target, action);
        }
    }

    fn revoke_trust(&self, workspace: WorkspaceId) {
        let Some(owner) = self.0.load() else { return };
        let listed = owner.context().server_workspaces();
        let entry = match self.member(workspace) {
            Some(target) => target.folder().project().and_then(|folder| listed.entry_of(&folder)),
            None => self.unopened(workspace),
        };
        if let Some(entry) = entry {
            let cx = owner.context();
            cx.beyond().workspaces.revoke_trust(cx, entry.id);
        }
    }
}

impl OpenHost for Owner {
    fn open(&self, folder: PathBuf) {
        if let Some(owner) = self.0.load() {
            crate::window::open_project_from(owner.context(), folder, Some(owner.clone()));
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
}

impl ServersHost for Owner {
    fn add_server(&self) {
        if let Some(owner) = self.0.load() {
            owner.context().beyond().workspaces.ask_to_add_server(&owner);
        }
    }

    fn create_on(&self, server: &str) {
        if let Some(owner) = self.0.load() {
            owner.context().beyond().workspaces.create_on(&owner, server);
        }
    }

    fn keeps(&self, server: &str) -> bool {
        self.0.load().is_some_and(|owner| {
            let cx = owner.context();
            cx.beyond().workspaces.keeps(cx, server)
        })
    }

    fn show_kept(&self, server: &str) {
        if let Some(owner) = self.0.load() {
            owner.context().beyond().workspaces.show_kept(&owner, server);
        }
    }

    fn remove_server(&self, server: &str) {
        if let Some(owner) = self.0.load() {
            let cx = owner.context();
            cx.beyond().workspaces.remove_server(cx, server);
        }
    }
}

#[cfg(test)]
mod tests;
