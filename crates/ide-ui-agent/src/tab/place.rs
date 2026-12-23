//! Where an agent tab stands: its workspace, the tab of the window that shows it, and what the window last read of the
//! session. A workspace that closed takes no more calls.

use std::cell::Cell;

use ide_ui_common::workspace_host::{AgentStatus, Notices, TabDecor, TabId, TabKind, Tabs, Workspace};
use objc2::rc::Retained;
use objc2_app_kit::NSView;

use crate::Agent;
use crate::look::AgentLook;
use crate::refresh::Shown;

pub(crate) struct Place {
    workspace: Workspace,
    /// The window's tab, once the window has it.
    tab: Cell<Option<TabId>>,
    read: Shown,
}

impl Place {
    pub(crate) fn new(workspace: Workspace) -> Place {
        Place {
            workspace,
            tab: Cell::new(None),
            read: Shown::default(),
        }
    }

    /// The tab's workspace, also after it closed.
    pub(crate) fn workspace(&self) -> &Workspace {
        &self.workspace
    }

    /// The tab's workspace while it is open.
    pub(crate) fn open_workspace(&self) -> Option<Workspace> {
        self.workspace.load()
    }

    pub(crate) fn is_in(&self, workspace: &Workspace) -> bool {
        self.workspace.is_open() && self.workspace == *workspace
    }

    pub(crate) fn tab(&self) -> Option<TabId> {
        self.tab.get()
    }

    /// Whether the workspace still holds the tab, as it does while the window of a workspace off screen went.
    pub(crate) fn is_held(&self) -> bool {
        self.tab.get().is_some_and(|tab| self.workspace.holds_tab(tab))
    }

    /// Adds `view` to the tab bar of `workspace` under `key`, in the colours of `agent`.
    pub(crate) fn enter(&self, workspace: &Workspace, key: String, agent: &Agent, view: Retained<NSView>) {
        let id = workspace.add_tab(TabKind::Agent, Some(key), agent.name(), view);
        self.tab.set(id);
        if let Some(id) = id {
            workspace.set_tab_tint(id, &agent.colour());
            if let Some(colors) = agent.four_colours() {
                workspace.set_tab_four_colours(id, colors);
            }
        }
    }

    /// The open workspace and the tab in its window.
    fn in_window(&self) -> Option<(Workspace, TabId)> {
        self.open_workspace().zip(self.tab.get())
    }

    pub(crate) fn set_title(&self, title: &str) {
        if let Some((workspace, tab)) = self.in_window() {
            workspace.set_tab_title(tab, title);
        }
    }

    /// Shows the status `read` finds, which is asked only while the window has the tab.
    pub(crate) fn set_status(&self, read: impl FnOnce() -> AgentStatus) {
        if let Some((workspace, tab)) = self.in_window() {
            workspace.set_tab_status(tab, read());
        }
    }

    /// Has the window read again what it shows of the session where `title` or `status` differs from what it read.
    pub(crate) fn activity_changed(&self, title: String, status: AgentStatus) {
        if self.read.moved((title, status))
            && let Some(workspace) = self.open_workspace()
        {
            workspace.refresh_activity();
        }
    }
}
