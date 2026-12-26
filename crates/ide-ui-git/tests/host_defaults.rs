//! What an app gets from the Git panel's `Host` without saying more: git runs on this Mac, the hooks of a remote
//! workspace and of the worktrees do nothing, and a diff preview tab that the next one replaces unless the user kept it
//! or closed it. The tabs hold AppKit views, made on the main thread alone, which the test harness never runs a test
//! on, so this test has a `main` of its own.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_git::{Untracked, Where};
use ide_ui_common::workspace_host::{
    AgentStatus, AppEnvHost, FilesHost, IdentityHost, NoticesHost, TabDecorHost, TabId, TabKind, TabsHost, TrustHost,
    WorkspaceId,
};
use ide_ui_git::{Host, State, Style};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSColor, NSView, NSWindow};

const WORKSPACE: WorkspaceId = WorkspaceId::new(1);

/// The tabs of the one workspace: each tab's id with its key, and the tabs the panel closed.
struct Tabs {
    open: Vec<(TabId, Option<String>)>,
    closed: Vec<TabId>,
    next: u64,
}

/// The app as far as the Git panel's defaults need one: a workspace that keeps its tabs in a list.
struct Stub {
    tabs: Mutex<Tabs>,
}

thread_local! {
    static STATE: Rc<State> = Rc::new(State::default());
}

static STUB: Stub = Stub {
    tabs: Mutex::new(Tabs {
        open: Vec::new(),
        closed: Vec::new(),
        next: 0,
    }),
};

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
        None
    }
}

impl TrustHost for Stub {
    fn is_trusted(&self, _workspace: WorkspaceId) -> bool {
        false
    }

    fn ask_trust_again(&self, _workspace: WorkspaceId) {}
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

    fn select_tab_with_key(&self, workspace: WorkspaceId, key: &str) -> bool {
        self.tab_with_key(workspace, key).is_some()
    }

    fn set_tab_title(&self, _workspace: WorkspaceId, _tab: TabId, _title: &str) {}

    fn select_tab(&self, _workspace: WorkspaceId, _tab: TabId) {}

    fn close_tab(&self, _workspace: WorkspaceId, tab: TabId) {
        let mut tabs = self.tabs.lock_ignoring_poison();
        tabs.open.retain(|(id, _)| *id != tab);
        tabs.closed.push(tab);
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

    fn show_panel(&self, _workspace: WorkspaceId) {}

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

/// The open tabs' keys and the tabs closed so far.
fn tabs() -> (Vec<Option<String>>, Vec<u64>) {
    let tabs = STUB.tabs.lock_ignoring_poison();
    (
        tabs.open.iter().map(|(_, key)| key.clone()).collect(),
        tabs.closed.iter().map(|id| id.get()).collect(),
    )
}

fn key(text: &str) -> Option<String> {
    Some(text.to_string())
}

/// The defaults that only matter to an app with remote workspaces or worktrees leave the tabs as they are, and git
/// runs on this Mac.
fn defaults_do_nothing(root: &Path) {
    STUB.panel_ready(WORKSPACE);
    STUB.ask_run_there(root);
    STUB.head_moved(root);
    STUB.open_workspace(&root.join("worktree"));
    #[cfg(feature = "worktrees")]
    STUB.show_order(WORKSPACE, "order-1");
    assert!(matches!(STUB.place(root), Where::Here), "git runs here by default");
    assert_eq!(STUB.askpass_program(), None, "git asks nothing without a helper");
    assert_eq!(
        STUB.front_file(WORKSPACE),
        None,
        "the Git menu knows no document in front"
    );
    assert_eq!(
        STUB.web_link("git@github.com:a/b.git", "c", None),
        None,
        "no pages without the app's"
    );
    let (kept, heard) = std::sync::mpsc::channel();
    STUB.kept_password(
        "git:https://a@example.com",
        Box::new(move |password| drop(kept.send(password))),
    );
    assert_eq!(heard.try_recv().ok(), Some(None), "no keychain answers at once");
    assert_eq!(tabs(), (Vec::new(), Vec::new()));
}

/// A diff preview tab gives way to the next one, unless the user kept it or closed it already.
fn previews_replace_each_other(mtm: MainThreadMarker) {
    let preview = |name: &str| {
        let view = NSView::new(mtm);
        STUB.add_preview_tab(WORKSPACE, TabKind::Diff, &format!("diff:{name}"), name, view);
    };

    preview("a");
    assert_eq!(tabs(), (vec![key("diff:a")], vec![]));
    preview("b");
    assert_eq!(
        tabs(),
        (vec![key("diff:b")], vec![1]),
        "the second preview replaces the first"
    );

    STUB.keep_tab(WORKSPACE, TabId::new(99));
    preview("c");
    assert_eq!(
        tabs(),
        (vec![key("diff:c")], vec![1, 2]),
        "keeping another tab leaves the preview a preview"
    );

    STUB.keep_tab(WORKSPACE, TabId::new(3));
    preview("d");
    assert_eq!(
        tabs(),
        (vec![key("diff:c"), key("diff:d")], vec![1, 2]),
        "a kept tab stays"
    );

    STUB.tabs.lock_ignoring_poison().open.retain(|(id, _)| id.get() != 4);
    preview("e");
    assert_eq!(
        tabs(),
        (vec![key("diff:c"), key("diff:e")], vec![1, 2]),
        "a preview the user closed is not closed again"
    );
}

fn main() {
    let mtm = MainThreadMarker::new().expect("a test without the harness runs on the main thread");
    let _ = NSApplication::sharedApplication(mtm);
    ide_ui_common::workspace_host::install(&STUB);
    ide_ui_git::install(&STUB);
    defaults_do_nothing(Path::new("/tmp/repository"));
    previews_replace_each_other(mtm);
    println!("git host defaults: git runs here, previews give way to the next one");
}
