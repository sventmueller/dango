//! Where the apps' windows and workspaces behave differently: the values each app hands the model.

/// How an app's windows and workspaces behave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    /// Each window's first workspace is pinned: a terminal of the window's own, always first, never removed and never
    /// stored; else every workspace is a folder the user opened.
    pub pinned_first: bool,
    /// What closing a workspace's last tab does.
    pub last_tab: LastTab,
    /// Closing the app's last window quits the app, which keeps every workspace, tab and session for the next start;
    /// where workspaces can be turned off, only while they are on.
    pub last_window_quits: bool,
    /// The user can turn workspaces off, and every window's workspaces then come apart into windows of their own.
    pub switchable: bool,
    /// Where the user's trust is kept.
    pub trust: Trust,
}

/// What closing a workspace's last tab does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LastTab {
    /// The workspace stays in the list without tabs and gives its place to the first workspace with tabs.
    GivesWay,
    /// The workspace stays in front with a page of its own in place of the tab; only removing it ends it.
    Stays,
}

/// Where the user's trust is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trust {
    /// Per folder on disk, so every workspace and window of a folder shares it.
    PerFolder,
    /// Per workspace in what the app stores of its windows.
    PerWorkspace,
}

impl Policy {
    /// Whether the restore stores each workspace's trust with it.
    pub fn stores_trust(&self) -> bool {
        self.trust == Trust::PerWorkspace
    }

    /// Whether workspaces are on, as the user's switch `switched_on` says where they can be turned off.
    pub fn enabled(&self, switched_on: bool) -> bool {
        !self.switchable || switched_on
    }
}
