//! What the self-test reads from and does with the thread worktrees a Git panel lists.

use std::path::{Path, PathBuf};

use objc2::sel;

use crate::model::RowKey;
use crate::panel;
use ide_ui_common::workspace_host::AsWorkspace;

/// A thread worktree as its row shows it: folder, branch, ahead, behind and the files it changed.
pub(crate) type TreeSeen = (PathBuf, String, usize, usize, Vec<PathBuf>);

/// The thread worktrees the panel lists.
pub fn worktrees(controller: &(impl AsWorkspace + ?Sized)) -> Vec<TreeSeen> {
    let controller = &controller.as_workspace();
    let Some(panel) = panel::of(controller) else {
        return Vec::new();
    };
    let state = panel.read();
    state
        .model
        .worktrees
        .iter()
        .map(|w| {
            let files = w.changed.iter().map(|f| f.path.clone()).collect();
            (w.tree.path.clone(), w.tree.branch.clone(), w.ahead, w.behind, files)
        })
        .collect()
}

/// The files the list shows below the worktree at `tree`.
pub fn tree_rows(controller: &(impl AsWorkspace + ?Sized), tree: &Path) -> Vec<PathBuf> {
    let controller = &controller.as_workspace();
    let Some(panel) = panel::of(controller) else {
        return Vec::new();
    };
    let ui = panel.built_ui();
    let outline = &ui.outline;
    (0..outline.numberOfRows())
        .filter_map(|row| outline.itemAtRow(row))
        .filter_map(|item| match panel::key_of(&item)? {
            RowKey::WorktreeFile(at, file) if at == tree => Some(file),
            _ => None,
        })
        .collect()
}

/// What a worktree row offers.
#[derive(Debug, Clone, Copy)]
#[expect(missing_docs, reason = "the names say it")]
pub enum TreeAction {
    TakeOver,
    OpenThread,
    KeepBranch,
    Remove,
    ShowOrder,
}

/// Runs `action` on the worktree at `tree`, as its menu item does.
pub fn tree_action(controller: &(impl AsWorkspace + ?Sized), tree: &Path, action: TreeAction) {
    let controller = &controller.as_workspace();
    let selector = match action {
        TreeAction::TakeOver => sel!(ideGitTakeOver:),
        TreeAction::OpenThread => sel!(ideGitOpenThread:),
        TreeAction::KeepBranch => sel!(ideGitKeepBranch:),
        TreeAction::Remove => sel!(ideGitRemoveTree:),
        TreeAction::ShowOrder => sel!(ideGitShowOrder:),
    };
    if let Some(panel) = panel::of(controller) {
        panel.run_row_action(selector, vec![RowKey::Worktree(tree.to_path_buf())]);
    }
}

/// Opens the worktree's row and shows the diff of its `file`, as a double click on the file's row does.
pub fn show_tree_diff(controller: &(impl AsWorkspace + ?Sized), tree: &Path, file: &Path) {
    let controller = &controller.as_workspace();
    let Some(panel) = panel::of(controller) else { return };
    let item = panel.item_for(&RowKey::Worktree(tree.to_path_buf()));
    // SAFETY: The item is one the data source hands to this view, kept alive by the panel.
    unsafe { panel.built_ui().outline.expandItem(Some(&item)) };
    let key = RowKey::WorktreeFile(tree.to_path_buf(), file.to_path_buf());
    panel.run_row_action(sel!(ideGitDiff:), vec![key]);
}

/// Opens the worktree's `file` in the editor, as its menu item does.
pub fn open_tree_file(controller: &(impl AsWorkspace + ?Sized), tree: &Path, file: &Path) {
    let controller = &controller.as_workspace();
    if let Some(panel) = panel::of(controller) {
        let key = RowKey::WorktreeFile(tree.to_path_buf(), file.to_path_buf());
        panel.run_row_action(sel!(ideGitOpen:), vec![key]);
    }
}

/// Rows and hunks of the diff tab of the worktree's `file`, once it has read its diff.
pub fn tree_diff_counts(controller: &(impl AsWorkspace + ?Sized), tree: &Path, file: &Path) -> Option<(usize, usize)> {
    let controller = &controller.as_workspace();
    crate::diff::find(controller, &crate::diff::since_key(tree, file)).map(|tab| tab.counts())
}
