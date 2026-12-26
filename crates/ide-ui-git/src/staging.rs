//! Staging, unstaging, resolving and discarding files of the working tree.

use std::path::PathBuf;

use ide_git::Repository;
use objc2_foundation::NSFileManager;
use splat_i18n::tf;

use super::host::with_panel;
use super::model::{FileRow, RowKey};
use super::panel::GitPanel;
use super::sheets;
use super::text::Problem;
use ide_ui_common::util::ns;
use model::Toggle;

mod model;

impl GitPanel {
    pub(crate) fn stage(&self, keys: &[RowKey]) {
        let paths = model::to_stage(&self.read().model, keys);
        stage_paths(self, paths);
    }

    pub(crate) fn unstage(&self, keys: &[RowKey]) {
        let paths = model::to_unstage(&self.read().model, keys);
        if !paths.is_empty() {
            self.run_local(move |repo| repo.unstage(&paths));
        }
    }

    /// Stages files whose conflicts the user resolved, which tells git they are done.
    pub(crate) fn resolve(&self, keys: &[RowKey]) {
        let paths = model::to_resolve(&self.read().model, keys);
        stage_paths(self, paths);
    }

    pub(crate) fn stage_all(&self) {
        self.run_local(Repository::stage_all);
    }

    pub(crate) fn unstage_all(&self) {
        self.run_local(Repository::unstage_all);
    }

    /// Asks, then drops unstaged changes and moves untracked files to the Trash.
    pub(crate) fn discard(&self, keys: &[RowKey]) {
        let rows = model::to_discard(&self.read().model, keys);
        let (Some(first), Some(window)) = (rows.first(), self.controller().and_then(|c| c.window())) else {
            return;
        };
        let (message, info, action) = model::discard_texts(first, &rows);
        let id = self.id();
        sheets::confirm(&window, &message, info, action, move || {
            with_panel(id, |panel| discard_confirmed(panel, rows));
        });
    }
}

/// Stages `paths`, which for files with conflicts says that the user resolved or deleted them.
pub(crate) fn stage_paths(panel: &GitPanel, paths: Vec<PathBuf>) {
    if !paths.is_empty() {
        panel.run_local(move |repo| repo.stage(&paths));
    }
}

/// Space: stages what is unstaged and unstages what is staged; on a section's row, all of its files, as the section's
/// button does.
pub(crate) fn toggle(panel: &GitPanel, keys: Vec<RowKey>) {
    match model::toggle(keys) {
        Toggle::StageAll => panel.stage_all(),
        Toggle::UnstageAll => panel.unstage_all(),
        Toggle::Each {
            stage: unstaged,
            unstage: staged,
        } => {
            panel.stage(&unstaged);
            panel.unstage(&staged);
        }
    }
}

fn discard_confirmed(panel: &GitPanel, rows: Vec<FileRow>) {
    let Some(root) = panel.repo().map(|r| r.root().to_path_buf()) else {
        return;
    };
    let (new, tracked): (Vec<FileRow>, Vec<FileRow>) = rows.into_iter().partition(FileRow::only_copy);
    let mut marked: Vec<PathBuf> = Vec::new();
    let manager = NSFileManager::defaultManager();
    for row in &new {
        let url = objc2_foundation::NSURL::fileURLWithPath(&ns(&root.join(row.path()).to_string_lossy()));
        if let Err(error) = manager.trashItemAtURL_resultingItemURL_error(&url, None) {
            panel.set_problem(Some(Problem::plain(tf(
                "„{}“ ließ sich nicht in den Papierkorb legen: {}",
                &[
                    &row.path().display().to_string(),
                    &error.localizedDescription().to_string(),
                ],
            ))));
        } else if !row.untracked() {
            marked.push(row.path().to_path_buf());
        }
    }
    let paths: Vec<PathBuf> = tracked.iter().map(|r| r.path().to_path_buf()).collect();
    if paths.is_empty() && marked.is_empty() {
        panel.start_refresh();
    } else {
        panel.run_local(move |repo| {
            repo.unstage(&marked)?;
            repo.discard(&paths)
        });
    }
}
