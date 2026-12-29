//! The window a workspaces panel belongs to, as the panel reaches it: its workspaces and what the panel does with them.

use std::path::PathBuf;

use ide_ui_common::workspace_host::WorkspaceId;

use super::Row;
use crate::model::PinnedRow;

/// What the panel lists.
pub trait RowsHost {
    /// The row above all others, if the host has one.
    fn pinned(&self) -> Option<PinnedRow> {
        None
    }
    /// The rows of the window's workspaces, in their order.
    fn rows(&self) -> Vec<Row>;
    /// The workspaces of the servers on other machines the app was added to, each under its heading after this Mac's
    /// own; none while there are none.
    fn sections(&self) -> Vec<Section> {
        Vec::new()
    }
}

pub trait WorkspacesHost {
    /// Shows what the row above all others stands for.
    fn show_pinned(&self) {}
    /// Shows `workspace` in place of the one that shows.
    fn show(&self, workspace: WorkspaceId);
    /// The name the user gave `workspace`.
    fn name(&self, workspace: WorkspaceId) -> Option<String>;
    /// Gives `workspace` the name `name`; an empty one goes back to the folder's.
    fn rename(&self, workspace: WorkspaceId, name: &str);
    /// Whether a double click on a workspace asks for its new name, as its context menu does.
    fn double_click_renames(&self) -> bool {
        true
    }
    fn move_to(&self, workspace: WorkspaceId, index: usize);
    /// Closes `workspace` alone; the next takes its place.
    fn remove(&self, workspace: WorkspaceId);
    fn connection(&self, workspace: WorkspaceId, action: RemoteAction);
    /// Takes back the trust the iPhone gave `workspace`'s folder.
    fn revoke_trust(&self, workspace: WorkspaceId) {
        let _ = workspace;
    }
}

pub trait OpenHost {
    fn open(&self, folder: PathBuf);
    /// The folders opened last, newest first.
    fn recent_folders(&self) -> Vec<PathBuf>;
    /// Asks for the machine of a new remote workspace and opens it as a workspace of the window.
    fn open_remote(&self);
}

pub trait ServersHost {
    /// Asks for a machine and adds its server, without a workspace.
    fn add_server(&self) {}
    /// Lets the user pick a folder on server `server` and makes a workspace there.
    fn create_on(&self, server: &str) {
        let _ = server;
    }
    /// Whether server `server` keeps automations or accounts to show.
    fn keeps(&self, server: &str) -> bool {
        let _ = server;
        false
    }
    /// Shows the automations and accounts server `server` keeps.
    fn show_kept(&self, server: &str) {
        let _ = server;
    }
    /// Forgets server `server`, whose workspaces stay on it.
    fn remove_server(&self, server: &str) {
        let _ = server;
    }
}

pub trait Host: RowsHost + WorkspacesHost + OpenHost + ServersHost {}

impl<T: RowsHost + WorkspacesHost + OpenHost + ServersHost> Host for T {}

/// An added server's heading and its workspaces in the panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// The key the host knows the server by.
    pub server: String,
    pub title: String,
    /// How its connection stands while it is not connected.
    pub detail: Option<String>,
    /// The whole reason behind `detail`, for the heading's tooltip.
    pub why: Option<String>,
    /// Whether a workspace can be made on it.
    pub takes_new: bool,
    pub rows: Vec<Row>,
}

/// What the context menu of a remote workspace's row does to its connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteAction {
    Reconnect,
    /// Closes it, which ends the workspace's terminals and agents.
    Disconnect,
    /// Asks where it connects to from now on.
    Edit,
    /// Offers to install the app's server on the machine, or to remove the one it installed.
    Server,
}
