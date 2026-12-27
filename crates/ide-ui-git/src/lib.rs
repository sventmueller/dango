//! The Git panel of a workspace, the diff tab and the branch item of the toolbar.
//!
//! The panel is a view the app places ([`panel_view`]), with the buttons of its title row ([`panel_accessory`]); it lays
//! out at the width it gets and opens diffs as tabs of the workspace. git runs off the main thread; where the user does
//! not trust the workspace it runs neutralised or not at all, as the app's [`Style`] says. Destructive operations, such
//! as discarding or deleting a stash entry, ask first.
//!
//! The modules in layers, each naming only those before it: the model, the texts and the pieces of a view (`model`,
//! `graph`, `cells`, `ui`, `lines`, `diff_view`); what a panel and its parts keep (`parts`, `watch`, `diff_tab`, `shared`); the
//! panel as AppKit sees it (`panel`); the app (`host`, `access`); what each part does, as methods the panel's actions
//! call (`history`, `stashes`, `trees`, `ops`, `refresh` and the like); the views that hold it all (`rows`, `views`).

mod access;
#[cfg(feature = "messages")]
mod ai_box;
mod askpass;
mod branches;
mod cells;
mod commands;
mod commit_actions;
mod commit_field;
mod composer;
mod diff;
mod diff_tab;
mod diff_view;
#[cfg(feature = "messages")]
mod draft;
mod file_history;
mod files;
mod graph;
mod graph_scope;
mod history;
mod history_tab;
mod host;
mod hover;
mod inline;
mod kept;
mod lines;
mod link;
mod list;
#[cfg(feature = "messages")]
pub mod message;
mod model;
mod ops;
mod panel;
mod parts;
#[cfg(feature = "selftest")]
pub mod probe;
mod progress;
mod prompts;
mod refresh;
mod remote;
mod reveal;
pub mod review;
mod row_actions;
mod rows;
#[cfg(feature = "secrets")]
mod secrets;
mod shared;
mod sheets;
mod staging;
mod stashes;
mod toolbar;
#[cfg(feature = "worktrees")]
mod trees;
mod ui;
mod views;
mod watch;
mod work;
#[cfg(feature = "worktrees")]
pub mod worktrees;

/// The settings this crate declares, for the app's registry of every setting.
pub const SETTINGS: &[ide_core::settings::Declared] = &[
    lines::choice::TWO_COLUMNS.declared(),
    #[cfg(feature = "messages")]
    message::source::MODEL.declared(),
    #[cfg(feature = "messages")]
    message::source::CONSENT.declared(),
];

use std::path::Path;
use std::rc::Rc;

use ide_git::panel as text;
use ide_ui_common::workspace_host::AsWorkspace;
use objc2::rc::Retained;
use objc2_app_kit::NSView;

pub use commands::menu;

pub use host::{Host, Style, install};
pub use ide_ui_common::alert::confirm_delete;
pub use lines::choice::settings_changed;
pub use lines::font_size_changed as diff_font_size_changed;
pub use link::{Lines, copy_commit_link, copy_line_link};
pub use panel::State;
pub use reveal::{reveal_commit, show_commit_diff};
pub use text::ago;
pub use toolbar::toolbar_item;
#[cfg(feature = "selftest")]
pub use toolbar::{choose as toolbar_choose, seen as toolbar_seen};
pub use work::git;

/// The view of the workspace's Git panel, built the first time it shows and again after it stayed out of view for a
/// while, which lets it go; `None` once the workspace closed.
pub fn panel_view(state: &Rc<State>, workspace: &(impl AsWorkspace + ?Sized)) -> Option<Retained<NSView>> {
    let workspace = &workspace.as_workspace();
    panel::GitPanel::attach(state, workspace).map(|panel| panel.built_ui().page.clone())
}

/// The buttons at the end of the title row of the workspace's Git panel, while [`panel_view`] has it built.
pub fn panel_accessory(state: &State, workspace: &(impl AsWorkspace + ?Sized)) -> Option<Retained<NSView>> {
    let ui = state.panels.of(workspace.as_workspace())?.ui()?;
    Some(Retained::into_super(ui.header.clone()))
}

/// Reads git for the workspace's Git panel without building its views, which [`panel_view`] does.
pub fn attach(state: &Rc<State>, workspace: &(impl AsWorkspace + ?Sized)) {
    panel::GitPanel::attach(state, &workspace.as_workspace());
}

/// Lets go of the views of the workspace's Git panel, which is out of view; what it read and the commit message stay,
/// and [`panel_view`] builds them again.
pub fn release_views(state: &State, workspace: &(impl AsWorkspace + ?Sized)) {
    if let Some(panel) = state.panels.of(workspace.as_workspace()) {
        panel.drop_ui();
    }
}

/// Lets go of the workspace's Git panel, as when the workspace closes or its panel stays shut; the next
/// [`panel_view`] builds it anew.
pub fn detach(state: &State, workspace: &(impl AsWorkspace + ?Sized)) {
    state.panels.detach(workspace.as_workspace());
}

/// Something changed below `root` on disk, in the working tree or in `.git`: the panels on view, or whose branch
/// shows in a toolbar on screen, read git again; the others once they show.
pub fn changed(state: &State, root: &Path) {
    for panel in state.panels.for_root(root) {
        panel.watch().changed(&panel);
    }
}

/// Only `files` below `root` changed on disk, no folder and nothing in `.git`: the panels of `state` read the status of
/// those files alone, as long as fewer than `ide_git::MOST_SCOPED_PATHS` gathered since their last read.
pub fn files_changed(state: &State, root: &Path, files: &[std::path::PathBuf]) {
    for panel in state.panels.for_root(root) {
        panel.watch().files_changed(&panel, files);
    }
}

/// The workspace's tab group came on screen with the branch in its toolbar: its panel reads git if something changed
/// while it was away.
pub fn shown(state: &State, workspace: &(impl AsWorkspace + ?Sized)) {
    if let Some(panel) = state.panels.of(workspace.as_workspace()) {
        panel.watch().read_if_unread(&panel);
    }
}

/// Opens the row of the worktree at `tree` in the workspace's Git panel, so its changed files and their diffs are at
/// hand, as the Leitstand's "Diff zeigen" asks.
#[cfg(feature = "worktrees")]
pub fn reveal_tree(state: &State, workspace: &(impl AsWorkspace + ?Sized), tree: &Path) {
    let Some(panel) = state.panels.of(workspace.as_workspace()) else {
        return;
    };
    let Some(ui) = panel.ui() else { return };
    let key = model::RowKey::Worktree(tree.to_path_buf());
    panel.list().tree().set_open(&ui.outline, &key, true);
    if let Some(row) = panel.list().tree().row_of(&ui.outline, &key) {
        ui.outline.scrollRowToVisible(row.cast_signed());
    }
}

/// Makes a worktree for a thread of the agent `agent` titled `title` in the workspace's repository and opens the thread
/// there.
#[cfg(feature = "worktrees")]
pub fn create_tree(state: &State, workspace: &(impl AsWorkspace + ?Sized), title: String, agent: String) {
    if let Some(panel) = state.panels.of(workspace.as_workspace()) {
        trees::create(&panel, title, agent);
    }
}

/// Whether the workspace's base path is a repository with a commit, as its Git panel read it last.
pub fn has_commit(state: &State, workspace: &(impl AsWorkspace + ?Sized)) -> bool {
    state.panels.of(workspace.as_workspace()).is_some_and(|panel| {
        let state = panel.read();
        state.phase == model::Phase::Ready && state.branch.commit.is_some()
    })
}

/// What a workspace's Git panel last read of its repository, for a page that sums the workspace up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    /// The branch HEAD is on; `None` when HEAD is detached.
    pub branch: Option<String>,
    /// How many files differ from HEAD in the index or the working tree.
    pub changed: usize,
    /// Commits ahead of and behind the upstream; `None` without one.
    pub ahead_behind: Option<(u32, u32)>,
    /// Lines added and removed in the tracked files against HEAD; `None` when git could not count them.
    pub lines: Option<(usize, usize)>,
}

/// What the workspace's Git panel last read, once it read a repository.
pub fn summary(state: &State, workspace: &(impl AsWorkspace + ?Sized)) -> Option<Summary> {
    let panel = state.panels.of(workspace.as_workspace())?;
    let read = panel.read();
    (read.phase == model::Phase::Ready).then(|| Summary {
        branch: read.branch.head.clone(),
        changed: read.model.changed_files(),
        ahead_behind: read.branch.ahead_behind,
        lines: read.lines,
    })
}

/// Where git runs for the repository at `root`: on this Mac, or on the server of a remote workspace; on the main
/// thread.
pub fn place(root: &Path) -> ide_git::Where {
    host::installed().map_or(ide_git::Where::Here, |host| host.place(root))
}

/// Stages `path`, a file of the workspace's repository whose conflicts the user resolved in the editor or whose
/// deletion settled them, through the workspace's Git panel: `content`, the bytes the editor checked, as they are,
/// whatever the file holds by now, else the file as it is.
pub fn stage_resolved(state: &State, workspace: &(impl AsWorkspace + ?Sized), path: &Path, content: Option<Vec<u8>>) {
    let Some(panel) = state.panels.of(workspace.as_workspace()) else {
        return;
    };
    match content {
        Some(content) => {
            let path = path.to_path_buf();
            panel.run_local(move |repo| ide_git::stage_content(repo, &path, content));
        }
        None => staging::stage_paths(&panel, vec![path.to_path_buf()]),
    }
}

/// Whether [`show_file_history`] can show the commits that changed `file`: where the user trusts the workspace, its
/// panel reads a repository, and the file lies in the workspace's folder, that repository or a worktree of it.
pub fn offers_file_history(state: &State, workspace: &(impl AsWorkspace + ?Sized), file: &Path) -> bool {
    let panel = state.panels.of(workspace.as_workspace());
    panel.is_some_and(|panel| file_history::of_file(&panel, file).is_some())
}

/// Opens a tab of the workspace with the commits that changed `file`, across renames, and the diff of the chosen one
/// for that file alone; nothing where [`offers_file_history`] says no.
pub fn show_file_history(state: &State, workspace: &(impl AsWorkspace + ?Sized), file: &Path) {
    if let Some(panel) = state.panels.of(workspace.as_workspace())
        && let Some(asked) = file_history::of_file(&panel, file)
    {
        file_history::show(&panel, asked);
    }
}

/// Opens the diff of the uncommitted changes of `file`, by its real path; whether it has any.
pub fn show_changes_of(state: &State, workspace: &(impl AsWorkspace + ?Sized), file: &Path) -> bool {
    let Some(panel) = state.panels.of(workspace.as_workspace()) else {
        return false;
    };
    panel.show_changes_of(file)
}

/// Reads git again for the workspace's Git panel, as after a change it made.
pub fn refresh(state: &State, workspace: &(impl AsWorkspace + ?Sized)) {
    if let Some(panel) = state.panels.of(workspace.as_workspace()) {
        panel.start_refresh();
    }
}

/// The user's trust in the workspace changed: its repository is found again under the new policy.
pub fn trust_changed(state: &State, workspace: &(impl AsWorkspace + ?Sized)) {
    if let Some(panel) = state.panels.of(workspace.as_workspace()) {
        panel.trust_changed();
    }
}

/// The user's trust in the workspaces whose base path is `root` changed, as [`trust_changed`] says for one.
pub fn trust_changed_in(state: &State, root: &Path) {
    for panel in state.panels.for_root(root) {
        panel.trust_changed();
    }
}
