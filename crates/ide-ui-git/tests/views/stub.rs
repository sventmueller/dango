//! An app as far as the Git panel needs one: a single open workspace, which the user does not trust, at a scratch
//! folder, with its tabs in a list.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_git::Untracked;
use ide_ui_common::workspace_host::{
    AgentStatus, AppEnvHost, FilesHost, IdentityHost, NoticesHost, TabDecorHost, TabId, TabKind, TabsHost, TrustHost,
    WorkspaceId,
};
use ide_ui_git::{Host, State, Style};
use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSView, NSWindow};

pub(crate) const WORKSPACE: WorkspaceId = WorkspaceId::new(1);

/// The tabs of the one workspace, each tab's id with its key.
struct Tabs {
    open: Vec<(TabId, Option<String>)>,
    next: u64,
}

/// The app as far as the Git panel needs one.
struct Stub {
    tabs: Mutex<Tabs>,
    /// What the panel asked of the app that has no other trace.
    heard: Mutex<Vec<&'static str>>,
}

thread_local! {
    static STATE: Rc<State> = Rc::new(State::default());
}

static STUB: Stub = Stub {
    tabs: Mutex::new(Tabs {
        open: Vec::new(),
        next: 0,
    }),
    heard: Mutex::new(Vec::new()),
};

static ROOT: OnceLock<PathBuf> = OnceLock::new();

impl IdentityHost for Stub {
    fn is_open(&self, workspace: WorkspaceId) -> bool {
        workspace == WORKSPACE
    }

    fn frontmost(&self) -> Option<WorkspaceId> {
        Some(WORKSPACE)
    }

    fn ns_window(&self, _workspace: WorkspaceId) -> Option<Retained<NSWindow>> {
        None
    }

    fn project_root(&self, _workspace: WorkspaceId) -> Option<PathBuf> {
        ROOT.get().cloned()
    }
}

impl TrustHost for Stub {
    fn is_trusted(&self, _workspace: WorkspaceId) -> bool {
        false
    }

    fn ask_trust_again(&self, _workspace: WorkspaceId) {
        self.heard.lock_ignoring_poison().push("trust");
    }
}

impl TabsHost for Stub {
    fn add_tab(
        &self,
        _workspace: WorkspaceId,
        _kind: TabKind,
        key: Option<String>,
        _title: &str,
        _view: Retained<NSView>,
    ) -> Option<TabId> {
        let mut tabs = self.tabs.lock_ignoring_poison();
        tabs.next += 1;
        let id = TabId::new(tabs.next);
        tabs.open.push((id, key));
        Some(id)
    }

    fn add_preview_tab(
        &self,
        workspace: WorkspaceId,
        kind: TabKind,
        key: Option<String>,
        title: &str,
        view: Retained<NSView>,
    ) -> Option<TabId> {
        self.add_tab(workspace, kind, key, title, view)
    }

    fn keep_tab(&self, _workspace: WorkspaceId, _tab: TabId) {}

    fn select_tab_with_key(&self, workspace: WorkspaceId, key: &str) -> bool {
        self.tab_with_key(workspace, key).is_some()
    }

    fn set_tab_title(&self, _workspace: WorkspaceId, _tab: TabId, _title: &str) {}

    fn select_tab(&self, _workspace: WorkspaceId, _tab: TabId) {}

    fn close_tab(&self, _workspace: WorkspaceId, tab: TabId) {
        let mut tabs = self.tabs.lock_ignoring_poison();
        tabs.open.retain(|(id, _)| *id != tab);
    }

    fn selected_tab(&self, _workspace: WorkspaceId) -> Option<TabId> {
        self.tabs.lock_ignoring_poison().open.last().map(|(id, _)| *id)
    }

    fn tab_with_key(&self, _workspace: WorkspaceId, key: &str) -> Option<TabId> {
        let tabs = self.tabs.lock_ignoring_poison();
        tabs.open
            .iter()
            .find(|(_, k)| k.as_deref() == Some(key))
            .map(|(id, _)| *id)
    }

    fn rekey_tab(&self, _workspace: WorkspaceId, _tab: TabId, _key: Option<String>) {}

    fn holds_tab(&self, _workspace: WorkspaceId, tab: TabId) -> bool {
        self.tabs.lock_ignoring_poison().open.iter().any(|(id, _)| *id == tab)
    }
}

impl TabDecorHost for Stub {
    fn set_tab_status(&self, _workspace: WorkspaceId, _tab: TabId, _status: AgentStatus) {}

    fn set_tab_tint(&self, _workspace: WorkspaceId, _tab: TabId, _color: &NSColor) {}

    fn set_tab_four_colours(&self, _workspace: WorkspaceId, _tab: TabId, _colors: [Retained<NSColor>; 4]) {}
}

impl NoticesHost for Stub {
    fn show_notice(&self, _workspace: WorkspaceId, _text: &str) {}

    fn refresh_activity(&self, _workspace: WorkspaceId) {}
}

impl FilesHost for Stub {
    fn open_file(&self, _workspace: WorkspaceId, _path: &Path) {}
}

impl AppEnvHost for Stub {
    fn environment(&self, _wait: Duration) -> Option<Vec<(String, String)>> {
        None
    }
}

impl Host for Stub {
    fn state(&self) -> Rc<State> {
        STATE.with(Rc::clone)
    }

    fn style(&self) -> Style {
        Style {
            toolbar_id: "test.branch",
            runs_untrusted: false,
            on_demand: true,
            keeps_views: None,
            untracked: Untracked::All,
            header_always: false,
            stacked_commit_row: false,
            explanation_width: 200.0,
            diff_tab: TabKind::Diff,
            new_worktrees: false,
        }
    }

    fn diff_font_size(&self) -> f64 {
        12.0
    }

    fn unsaved_below(&self, _root: &Path) -> Vec<PathBuf> {
        Vec::new()
    }

    fn save_below(&self, _root: &Path, then: Box<dyn FnOnce(bool)>) {
        then(true);
    }

    fn check_disk_below(&self, _root: &Path) {}

    fn panel_ready(&self, _workspace: WorkspaceId) {}

    fn place(&self, _root: &Path) -> ide_git::Where {
        ide_git::Where::Here
    }

    fn head_moved(&self, _root: &Path) {}

    fn askpass_program(&self) -> Option<PathBuf> {
        None
    }

    fn kept_password(&self, _account: &str, then: Box<dyn FnOnce(Option<String>) + Send>) {
        then(None);
    }

    fn keep_password(&self, _account: &str, _password: Option<String>) {}

    fn open_workspace(&self, _path: &Path) {}

    fn show_panel(&self, _workspace: WorkspaceId) {}

    fn ask_run_there(&self, _root: &Path) {
        self.heard.lock_ignoring_poison().push("run there");
    }

    fn set_change_count(&self, _workspace: WorkspaceId, _count: usize) {}

    #[cfg(feature = "worktrees")]
    fn select_thread_in(&self, _folder: &Path) -> bool {
        false
    }

    #[cfg(feature = "worktrees")]
    fn thread_works_in(&self, _window: WorkspaceId, _folder: &Path) -> bool {
        false
    }

    #[cfg(feature = "worktrees")]
    fn open_thread(&self, _window: WorkspaceId, _tree: &ide_git::ThreadTree) {}

    #[cfg(feature = "worktrees")]
    fn set_up_tree(&self, _window: WorkspaceId, _root: &Path, _tree: &ide_git::ThreadTree) {}

    #[cfg(feature = "worktrees")]
    fn show_order(&self, _window: WorkspaceId, _order: &str) {}

    #[cfg(feature = "messages")]
    fn claude_program(&self, _env: &[(String, String)]) -> Option<PathBuf> {
        None
    }

    #[cfg(feature = "messages")]
    fn endpoint(&self, _id: &str) -> Option<ide_agent::Endpoint> {
        None
    }

    #[cfg(feature = "messages")]
    fn key(&self, _endpoint: &ide_agent::Endpoint) -> Option<ide_agent::ApiKey> {
        None
    }

    #[cfg(feature = "messages")]
    fn provider_error(&self, _error: &ide_agent::ProviderError) -> String {
        String::new()
    }
}

/// Installs the stub as the app, with the workspace at `root`.
pub(crate) fn install(root: &Path) {
    let _ = ROOT.set(root.to_path_buf());
    ide_ui_common::workspace_host::install(&STUB);
    ide_ui_git::install(&STUB);
}

/// The Git panels of the app.
pub(crate) fn state() -> Rc<State> {
    STATE.with(Rc::clone)
}

/// What the panel asked of the app so far.
pub(crate) fn heard() -> Vec<&'static str> {
    STUB.heard.lock_ignoring_poison().clone()
}
