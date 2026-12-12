//! The window a workspaces panel belongs to, as the panel reaches it: its workspaces and what the panel does with them.

use std::path::PathBuf;

use ide_ui_common::workspace_host::WorkspaceId;

use super::Row;

/// What a workspaces panel needs of the window whose sidebar holds it.
pub trait Host {
    /// The rows of the window's workspaces, in their order.
    fn rows(&self) -> Vec<Row>;
    /// Shows `workspace` in place of the one that shows.
    fn show(&self, workspace: WorkspaceId);
    /// The name the user gave `workspace`.
    fn name(&self, workspace: WorkspaceId) -> Option<String>;
    /// Gives `workspace` the name `name`; an empty one goes back to the folder's.
    fn rename(&self, workspace: WorkspaceId, name: &str);
    /// Moves `workspace` to `index` among the window's.
    fn move_to(&self, workspace: WorkspaceId, index: usize);
    /// Closes `workspace` alone; the next takes its place.
    fn remove(&self, workspace: WorkspaceId);
    /// Opens `folder` as a workspace of the window.
    fn open(&self, folder: PathBuf);
    /// The folders opened last, newest first.
    fn recent_folders(&self) -> Vec<PathBuf>;
    /// Asks for the machine of a new remote workspace and opens it as a workspace of the window (E25).
    fn open_remote(&self);
    /// Does `action` to the connection of the remote workspace `workspace`.
    fn connection(&self, workspace: WorkspaceId, action: RemoteAction);
}

/// What the context menu of a remote workspace's row does to its connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteAction {
    /// Opens it again.
    Reconnect,
    /// Closes it, which ends the workspace's terminals and agents.
    Disconnect,
    /// Asks where it connects to from now on.
    Edit,
    /// Offers to install the app's server on the machine, or to remove the one it installed.
    Server,
}
