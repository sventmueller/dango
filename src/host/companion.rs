//! What the iPhone companion of `ide-ui-companion` asks of Dango.

use std::path::{Path, PathBuf};

use ide_companion::{Action, CiSummary, GitSummary, Session, Want};
use ide_session::accounts::{Account, Harness};
use ide_ui_common::workspace_host::{AsWorkspace, TabId, Workspace};
use ide_ui_companion::{Answer, KeptAccounts, Remote, Terminal};
use ide_ui_terminal::TerminalView;
use objc2::rc::Retained;

use super::AppHost;

impl ide_ui_companion::LinkHost for AppHost {
    fn container(&self) -> &str {
        ide_product::ICLOUD_CONTAINER
    }
}

impl ide_ui_companion::SidebarHost for AppHost {
    fn workspaces(&self) -> Vec<Workspace> {
        let Some(cx) = self.try_context() else {
            return Vec::new();
        };
        let mut ordered: Vec<Retained<crate::window::WindowController>> = Vec::new();
        let is_shown = |c: &crate::window::WindowController| !c.is_closed() && !c.workspace().is_central();
        for controller in cx.windows().all().iter().filter(|c| is_shown(c)) {
            for member in crate::window::workspaces::members(controller)
                .into_iter()
                .filter(|c| is_shown(c))
            {
                if !ordered.iter().any(|seen| seen.id() == member.id()) {
                    ordered.push(member);
                }
            }
            if !ordered.iter().any(|seen| seen.id() == controller.id()) {
                ordered.push(controller.clone());
            }
        }
        ordered.iter().map(|c| c.as_workspace()).collect()
    }

    fn title(&self, workspace: Workspace) -> String {
        self.window(workspace.id())
            .map(|c| crate::window::workspaces::title_of(&c))
            .unwrap_or_default()
    }

    fn is_opening(&self, workspace: Workspace) -> bool {
        self.window(workspace.id())
            .is_some_and(|controller| controller.folder().is_loading())
    }

    fn when_opened(&self, workspace: Workspace, then: Box<dyn FnOnce()>) {
        if let Some(controller) = self.window(workspace.id()) {
            controller.folder().when_ready(move |_| then());
        }
    }
}

impl ide_ui_companion::PlacesHost for AppHost {
    fn remote(&self, workspace: Workspace) -> Option<Remote> {
        let remote = crate::window::remote_of(&*self.window(workspace.id())?)?;
        let target = remote.target();
        Some(Remote {
            base: remote.base.clone(),
            host: target.host,
            folder: target.folder,
        })
    }

    fn served(&self, workspace: Workspace) -> Option<String> {
        (self
            .window(workspace.id())
            .and_then(|window| crate::window::remote_of(&window)))
        .and_then(|remote| remote.served())
    }

    fn listed(&self, workspace: Workspace) -> Option<String> {
        let window = self.window(workspace.id())?;
        crate::window::workspaces::listed_entry(&window).map(|entry| entry.id)
    }

    fn server_terminal(&self, workspace: Workspace, tab: TabId) -> Option<u64> {
        crate::terminal::of_document(&*self.window(workspace.id())?, tab)?
            .joined()
            .server
    }

    fn server_tab(&self, workspace: Workspace, tab: TabId) -> Option<String> {
        let controller = self.window(workspace.id())?;
        let local = crate::server_tabs::local_of(&controller, tab)?;
        controller.context().server_tabs().tab_of(&local)
    }
}

impl ide_ui_companion::TerminalsHost for AppHost {
    fn terminals(&self, workspace: Workspace) -> Vec<Terminal> {
        self.window(workspace.id())
            .map(|controller| crate::window::workspaces::terminals(&controller))
            .unwrap_or_default()
    }

    fn terminal_view(&self, workspace: Workspace, tab: TabId) -> Option<Retained<TerminalView>> {
        let controller = self.window(workspace.id())?;
        let view = crate::terminal::of_document(&controller, tab)?;
        if controller.folder().is_trusted() {
            crate::terminal::wake(controller.context(), &view);
        }
        Some(view)
    }

    fn running(&self, _workspace: Workspace, tab: TabId) -> Option<String> {
        self.try_context()?
            .terminals()
            .shell_of_tab(tab)
            .and_then(|(running, _, _)| running)
    }

    fn open_terminal(&self, workspace: Workspace, cwd: &Path, command: Option<String>) -> Option<TabId> {
        crate::terminal::open_with(&*self.window(workspace.id())?, cwd, command)
    }
}

impl ide_ui_companion::SummariesHost for AppHost {
    fn git(&self, workspace: Workspace) -> Option<GitSummary> {
        let controller = self.window(workspace.id())?;
        let git = ide_ui_git::summary(controller.context().git(), &*controller)?;
        let (ahead, behind) = git.ahead_behind.unwrap_or((0, 0));
        Some(GitSummary {
            branch: git.branch,
            changes: clamped(git.changed),
            ahead,
            behind,
            lines: git.lines.map(|(added, removed)| (clamped(added), clamped(removed))),
        })
    }

    fn refresh_git(&self, workspace: Workspace) {
        if let Some(cx) = self.try_context() {
            ide_ui_git::refresh(cx.git(), &workspace);
        }
    }

    fn ci(&self, workspace: Workspace) -> Option<CiSummary> {
        crate::companion::ci_summary(&*self.window(workspace.id())?)
    }

    fn unsaved_below(&self, root: &Path) -> Vec<PathBuf> {
        crate::editor::unsaved_below(self.context().editor(), root)
    }
}

impl ide_ui_companion::TrustPolicyHost for AppHost {
    fn folder_trusted(&self, _workspace: Workspace, folder: &Path) -> bool {
        crate::trust::is_trusted_from(self.back(), folder)
    }

    fn runs_untrusted(&self) -> bool {
        false
    }
}

impl ide_ui_companion::AccountsHost for AppHost {
    fn accounts(&self) -> Vec<KeptAccounts> {
        match self.try_context() {
            Some(cx) if crate::agent_accounts::enabled() => crate::window::account_menu::kept(&cx),
            _ => Vec::new(),
        }
    }

    fn use_account(&self, harness: Harness, id: &str) {
        crate::agent_accounts::activate(harness, id);
        if let Some(cx) = self.try_context() {
            crate::window::account_menu::refresh_items(&cx);
        }
    }

    fn read_usage(&self, account: &Account) {
        if let Some(cx) = self.try_context() {
            crate::window::account_menu::read_usage(&cx, account);
        }
    }
}

impl ide_ui_companion::ExtrasHost for AppHost {
    fn orders(&self) -> bool {
        true
    }

    fn more_sessions(&self, workspace: Workspace, id: &str) -> Vec<Session> {
        let Some(controller) = self.window(workspace.id()) else {
            return Vec::new();
        };
        let Some(root) = controller.folder().project_root() else {
            return Vec::new();
        };
        crate::companion::orders_of(controller.context(), &root, id)
    }

    fn act(&self, prefix: &str, action: &Action, answer: Answer) {
        match self.try_context() {
            Some(cx) => crate::companion::act(&cx, prefix, action, answer),
            None => drop(answer),
        }
    }

    fn fetch(&self, prefix: &str, want: &Want, answer: Answer) {
        match self.try_context() {
            Some(cx) => crate::companion::fetch(&cx, prefix, want, answer),
            None => drop(answer),
        }
    }
}

fn clamped(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}
