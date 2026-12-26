//! The app as the Git panel reaches it: its editors, where the panel stands, and how it looks and reads; the rest of a
//! workspace it reaches through `ide_ui_common::workspace_host`.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use ide_git::Untracked;
use ide_ui_common::workspace_host::{TabKind, Workspace, WorkspaceId};

use crate::panel::State;

/// How an app's Git panels look and when they read git.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// The identifier of the branch's toolbar item.
    pub toolbar_id: &'static str,
    /// Git runs, neutralised, in a workspace the user does not trust; else the panel asks for the trust first and no
    /// git starts before it.
    pub runs_untrusted: bool,
    /// The panel is built and reads git once something of it shows, and waits while nothing does; else it reads git
    /// from the moment it is attached.
    pub on_demand: bool,
    /// How long the views stay built while the panel is out of view; `None` for as long as the workspace is open.
    pub keeps_views: Option<Duration>,
    /// How untracked folders are listed.
    pub untracked: Untracked,
    /// The remote buttons stay in the title row where there is no repository to use them on.
    pub header_always: bool,
    /// The amend checkbox stands above the commit button, for a sidebar too narrow for both; else beside it.
    pub stacked_commit_row: bool,
    /// The width at which the explanation in place of the list wraps.
    pub explanation_width: f64,
    pub diff_tab: TabKind,
    /// The branch menus offer a new worktree that opens as a workspace of its own.
    pub new_worktrees: bool,
}

/// What the Git panel needs of the app's editors, of the panel's place in the workspace's window, and with their
/// features of its threads and agent settings.
pub trait Host {
    /// The Git panel's state in the running app.
    fn state(&self) -> Rc<State>;
    fn style(&self) -> Style;
    /// The point size of the text in a diff.
    fn diff_font_size(&self) -> f64;
    /// The files below `root` with edits not yet saved.
    fn unsaved_below(&self, root: &Path) -> Vec<PathBuf>;
    /// Saves the open documents below `root` and calls `then` on the main thread once the writes are over, with
    /// whether all of them were saved.
    fn save_below(&self, root: &Path, then: Box<dyn FnOnce(bool)>);
    /// The open editors below `root` take what changed on disk.
    fn check_disk_below(&self, root: &Path);
    /// Puts the workspace's panels in place that still wait for its first frame, for a command that needs the Git
    /// panel now.
    fn panel_ready(&self, workspace: WorkspaceId);
    /// Where git runs for the repository at `root`: on this Mac, or on the server of a remote workspace once its user
    /// let it run programs there.
    fn place(&self, root: &Path) -> ide_git::Where;
    /// Asks the user whether the remote workspace at `root` may run programs on its server; a yes comes back as
    /// [`crate::trust_changed_in`].
    fn ask_run_there(&self, root: &Path);
    /// The commit of the repository at `root` on a remote workspace's server moved, which no watcher of this Mac sees:
    /// the editors below it compare with the new one.
    fn head_moved(&self, root: &Path);
    /// Opens `path`, a file with conflicts, in the editor with the bar that resolves them; an app without one opens the
    /// file.
    fn resolve_conflicts(&self, workspace: WorkspaceId, path: &Path) {
        if let Some(workspace) = Workspace::open(workspace) {
            ide_ui_common::workspace_host::Files::open_file(&workspace, path);
        }
    }
    /// The file of the document in front of the workspace, whose history the Git menu shows.
    fn front_file(&self, workspace: WorkspaceId) -> Option<PathBuf> {
        let _ = workspace;
        None
    }
    /// The program git and ssh start to ask for a password or passphrase during a fetch, pull or push the user
    /// started: the app's own executable, which asks the running app; `None` leaves them without questions.
    fn askpass_program(&self) -> Option<PathBuf>;
    /// Hands the password kept in the keychain for `account` to `then`, on any thread; `None` when none is kept or the
    /// keychain refused.
    fn kept_password(&self, account: &str, then: Box<dyn FnOnce(Option<String>) + Send>);
    /// Keeps `password` for `account` in the keychain, or forgets the one kept for `None`.
    fn keep_password(&self, account: &str, password: Option<String>);
    /// The link to `commit` on the web pages of the repository whose remote is at `url`, or with `lines` to the lines
    /// `first` to `last`, counted from 1, of the file at that path from the repository's root; `None` where the app
    /// knows no pages for the remote.
    fn web_link(&self, url: &str, commit: &str, lines: Option<(&str, usize, usize)>) -> Option<String> {
        let _ = (url, commit, lines);
        None
    }
    /// Brings the workspace's Git panel, with [`crate::panel_view`] for its content, into view.
    fn show_panel(&self, workspace: WorkspaceId);
    /// How many files of the workspace's repository have changes, for the symbol that opens the panel.
    fn set_change_count(&self, workspace: WorkspaceId, count: usize);
    /// Opens `path`, a new worktree of the workspace's repository, as a workspace of its own; only asked where
    /// [`Style::new_worktrees`] holds.
    fn open_workspace(&self, path: &Path);
    /// Brings the open thread that works in `folder` to the front; whether there was one.
    #[cfg(feature = "worktrees")]
    fn select_thread_in(&self, folder: &Path) -> bool;
    /// Whether a thread, or the session of a work order of `window`'s app, works in `folder`.
    #[cfg(feature = "worktrees")]
    fn thread_works_in(&self, window: WorkspaceId, folder: &Path) -> bool;
    /// Opens a thread of the worktree's agent in `tree` in `window`.
    #[cfg(feature = "worktrees")]
    fn open_thread(&self, window: WorkspaceId, tree: &ide_git::ThreadTree);
    /// Sets up `tree`, which was just made from the working copy `root` of `window`, as the project asks.
    #[cfg(feature = "worktrees")]
    fn set_up_tree(&self, window: WorkspaceId, root: &Path, tree: &ide_git::ThreadTree);
    /// Shows the work order `order` in the Leitstand of `window`.
    #[cfg(feature = "worktrees")]
    fn show_order(&self, window: WorkspaceId, order: &str);
    /// The `claude` program on the login shell's PATH.
    #[cfg(feature = "messages")]
    fn claude_program(&self, env: &[(String, String)]) -> Option<PathBuf>;
    /// The endpoint `id` among the providers of the app's built-in agent.
    #[cfg(feature = "messages")]
    fn endpoint(&self, id: &str) -> Option<ide_agent::Endpoint>;
    /// The key the user gave `endpoint`.
    #[cfg(feature = "messages")]
    fn key(&self, endpoint: &ide_agent::Endpoint) -> Option<ide_agent::ApiKey>;
    /// What a provider's error says, in the user's words.
    #[cfg(feature = "messages")]
    fn provider_error(&self, error: &ide_agent::ProviderError) -> String;
}

ide_ui_common::host_slot! {
    /// Makes `host` the app the Git panels belong to; once, before the first workspace opens.
    pub fn install(Host);
    pub(crate) fn host() expects "the app installs its host before the first Git panel";
}

/// The app's host, once it installed one.
pub(crate) fn installed() -> Option<&'static (dyn Host + Sync)> {
    HOST.get().copied()
}

pub(crate) fn style() -> Style {
    host().style()
}

/// The point size of the text in a diff; the default one before the app installed its host.
pub(crate) fn diff_font_size() -> f64 {
    installed().map_or(ide_ui_common::style::CODE, |host| host.diff_font_size())
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
