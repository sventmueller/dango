//! What an app gets from the Git panel's `Host` without saying more: no document in front and no web pages of a remote.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_git::Untracked;
use ide_ui_common::workspace_host::{TabKind, WorkspaceId};
use ide_ui_git::{Host, State, Style};

/// The app as far as the Git panel's defaults need one.
struct Stub;

impl Host for Stub {
    fn state(&self) -> Rc<State> {
        Rc::default()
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

    fn ask_run_there(&self, _root: &Path) {}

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

#[test]
fn an_app_without_documents_or_web_pages_for_a_remote_offers_neither() {
    assert_eq!(
        Stub.front_file(WorkspaceId::new(1)),
        None,
        "the Git menu knows no document in front"
    );
    assert_eq!(
        Stub.web_link("git@github.com:a/b.git", "c", None),
        None,
        "no pages without the app's"
    );
}
