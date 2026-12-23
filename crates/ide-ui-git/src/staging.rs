//! Staging, unstaging, resolving and discarding files of the working tree.

use std::path::PathBuf;

use ide_git::Repository;
use objc2_foundation::NSFileManager;
use splat_i18n::tf;

use super::model::{FileRow, RowKey};
use super::panel::{GitPanel, with_panel};
use super::sheets;
use super::text::Problem;
use ide_ui_common::util::ns;
use model::Toggle;

mod model;

pub(crate) fn stage(panel: &GitPanel, keys: &[RowKey]) {
    let paths = model::to_stage(&panel.read().model, keys);
    stage_paths(panel, paths);
}

pub(crate) fn unstage(panel: &GitPanel, keys: &[RowKey]) {
    let paths = model::to_unstage(&panel.read().model, keys);
    if !paths.is_empty() {
        panel.run_local(move |repo| repo.unstage(&paths));
    }
}

/// Stages files whose conflicts the user resolved, which tells git they are done.
pub(crate) fn resolve(panel: &GitPanel, keys: &[RowKey]) {
    let paths = model::to_resolve(&panel.read().model, keys);
    stage_paths(panel, paths);
}

/// Stages `paths`, which for files with conflicts says that the user resolved or deleted them.
pub(crate) fn stage_paths(panel: &GitPanel, paths: Vec<PathBuf>) {
    if !paths.is_empty() {
        panel.run_local(move |repo| repo.stage(&paths));
    }
}

pub(crate) fn stage_all(panel: &GitPanel) {
    panel.run_local(Repository::stage_all);
}

pub(crate) fn unstage_all(panel: &GitPanel) {
    panel.run_local(Repository::unstage_all);
}

/// Space: stages what is unstaged and unstages what is staged; on a section's row, all of its files, as the section's
/// button does.
pub(crate) fn toggle(panel: &GitPanel, keys: Vec<RowKey>) {
    match model::toggle(keys) {
        Toggle::StageAll => stage_all(panel),
        Toggle::UnstageAll => unstage_all(panel),
        Toggle::Each {
            stage: unstaged,
            unstage: staged,
        } => {
            stage(panel, &unstaged);
            unstage(panel, &staged);
        }
    }
}

/// Asks, then drops unstaged changes and moves untracked files to the Trash.
pub(crate) fn discard(panel: &GitPanel, keys: &[RowKey]) {
    let rows = model::to_discard(&panel.read().model, keys);
    let (Some(first), Some(window)) = (rows.first(), panel.controller().and_then(|c| c.window())) else {
        return;
    };
    let (message, info, action) = model::discard_texts(first, &rows);
    let id = panel.id();
    sheets::confirm(&window, &message, info, action, move || {
        with_panel(id, |panel| discard_confirmed(panel, rows));
    });
}

fn discard_confirmed(panel: &GitPanel, rows: Vec<FileRow>) {
    let Some(root) = panel.repo().map(|r| r.root().to_path_buf()) else {
        return;
    };
    let (untracked, tracked): (Vec<FileRow>, Vec<FileRow>) = rows.into_iter().partition(FileRow::untracked);
    let manager = NSFileManager::defaultManager();
    for row in &untracked {
        let url = objc2_foundation::NSURL::fileURLWithPath(&ns(&root.join(row.path()).to_string_lossy()));
        if let Err(error) = manager.trashItemAtURL_resultingItemURL_error(&url, None) {
            panel.set_problem(Some(Problem::plain(tf(
                "„{}“ ließ sich nicht in den Papierkorb legen: {}",
                &[
                    &row.path().display().to_string(),
                    &error.localizedDescription().to_string(),
                ],
            ))));
        }
    }
    let paths: Vec<PathBuf> = tracked.iter().map(|r| r.path().to_path_buf()).collect();
    if paths.is_empty() {
        panel.start_refresh();
    } else {
        panel.run_local(move |repo| repo.discard(&paths));
    }
}
