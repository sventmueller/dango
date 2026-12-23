//! What the Git panel does with a row, a merge or rebase that waits, and a folder without a repository; and what every
//! git command of the panel shares: one runs at a time, and a problem it meets shows above the list.

use std::path::PathBuf;

use ide_git::Repository;
use ide_ui_common::workspace_host::{Files, Workspace};
use objc2::runtime::Sel;
use objc2::sel;
use splat_i18n::t;

use super::model::{FileRow, Phase, RowKey, Section, Task};
use super::panel::{GitPanel, with_panel};
use super::text::Problem;
use super::{sheets, staging, work};

impl GitPanel {
    /// Runs `operation` on the git lane, then reads the repository again.
    pub(crate) fn run_local(&self, operation: impl FnOnce(&Repository) -> ide_git::Result<()> + Send + 'static) {
        let Some(repo) = self.repo() else { return };
        let id = self.id();
        let queued = work::local(
            move || operation(&repo),
            move |result| with_panel(id, |panel| panel.local_done(result)),
        );
        if !queued {
            self.set_problem(Some(Problem::plain(t(
                "Git ist gerade ausgelastet. Versuch es gleich noch einmal.",
            ))));
        }
    }

    pub(super) fn local_done(&self, result: Option<ide_git::Result<()>>) {
        match result {
            Some(Ok(())) => {}
            Some(Err(error)) => self.report(&error),
            None => self.set_problem(Some(Problem::plain(t("Git ist unerwartet abgebrochen.")))),
        }
        self.start_refresh();
    }

    /// Marks `task` as running, or refuses when something else runs.
    pub(super) fn begin(&self, task: Task, cancel: Option<ide_git::Cancel>) -> bool {
        let begun = self.state().begin(task, cancel);
        if begun {
            self.update_busy();
            self.show_problem();
        }
        begun
    }

    pub(super) fn end(&self) {
        self.state().busy = None;
        self.update_busy();
    }
}

/// Runs the row action `action` on `keys`, as its button or menu item would.
pub(crate) fn run_row_action(panel: &GitPanel, action: Sel, keys: Vec<RowKey>) {
    #[cfg(feature = "worktrees")]
    if super::trees::run_action(panel, action, &keys) {
        return;
    }
    if action == sel!(ideGitStage:) {
        staging::stage(panel, &keys);
    } else if action == sel!(ideGitUnstage:) {
        staging::unstage(panel, &keys);
    } else if action == sel!(ideGitDiscard:) {
        staging::discard(panel, &keys);
    } else if action == sel!(ideGitOpen:) {
        open(panel, keys);
    } else if action == sel!(ideGitResolve:) {
        staging::resolve(panel, &keys);
    } else if action == sel!(ideGitDiff:)
        && let Some(key) = keys.first()
    {
        show_diff(panel, key, false);
    } else if action == sel!(ideGitApplyStash:) {
        panel.stashes().apply(panel, &keys, ide_git::Unstash::Apply);
    } else if action == sel!(ideGitPopStash:) {
        panel.stashes().apply(panel, &keys, ide_git::Unstash::Pop);
    } else if action == sel!(ideGitDropStash:) {
        panel.stashes().delete(panel, &keys);
    } else {
        panel.history().run_action(panel, action, &keys);
    }
}

pub(crate) fn open(panel: &GitPanel, keys: Vec<RowKey>) {
    #[cfg(feature = "worktrees")]
    super::trees::open_files(panel, &keys);
    panel.history().open_files(panel, &keys);
    let (Some(controller), Some(repo)) = (panel.controller(), panel.repo()) else {
        return;
    };
    let files = keys.iter().filter_map(|key| match key {
        RowKey::File(_, path) => Some(repo.root().join(path)),
        _ => None,
    });
    open_there(controller, files.collect());
}

pub(crate) fn show_diff(panel: &GitPanel, key: &RowKey, preview: bool) {
    #[cfg(feature = "worktrees")]
    if let RowKey::WorktreeFile(tree, file) = key {
        return super::trees::show_diff(panel, tree, file, preview);
    }
    if let RowKey::CommitFile(hash, file) = key {
        return panel.history().show_diff(panel, hash, file, preview);
    }
    if let RowKey::StashFile(hash, file) = key {
        return panel.stashes().show_diff(panel, hash, file, preview);
    }
    let (Some(controller), Some(repo), RowKey::File(section, path)) = (panel.controller(), panel.repo(), key) else {
        return;
    };
    let Some(shared) = panel.shared() else { return };
    if panel.read().model.file(*section, path).is_some_and(FileRow::is_folder) {
        return;
    }
    super::diff::show(
        &shared,
        &controller,
        repo.root(),
        path,
        *section == Section::Staged,
        preview,
    );
}

/// Carries on the merge or rebase once its conflicts are resolved.
pub(crate) fn continue_operation(panel: &GitPanel) {
    let Some(repo) = panel.repo() else { return };
    if !panel.begin(Task::Continue, None) {
        return;
    }
    let id = panel.id();
    work::long(
        move || repo.continue_operation(),
        move |result| with_panel(id, |panel| panel.remote().done(panel, result)),
    );
}

/// Asks, then abandons the merge or rebase and puts back the state before it.
pub(crate) fn abort_operation(panel: &GitPanel) {
    let operation = panel.read().operation;
    let (Some(operation), Some(window)) = (operation, panel.controller().and_then(|c| c.window())) else {
        return;
    };
    let id = panel.id();
    sheets::confirm(
        &window,
        super::progress::abort_question(operation),
        t("Git stellt den Stand von vorher wieder her; deine bisherigen Konfliktlösungen gehen verloren."),
        t("Vorgang abbrechen"),
        move || {
            with_panel(id, |panel| {
                let Some(repo) = panel.repo() else { return };
                if !panel.begin(Task::Abort, None) {
                    return;
                }
                work::long(
                    move || repo.destructive().abort_operation(),
                    move |result| with_panel(id, |panel| panel.remote().done(panel, result)),
                );
            });
        },
    );
}

pub(crate) fn init_repository(panel: &GitPanel) {
    let root = panel.root().to_path_buf();
    let at = work::At::of(panel.policy(), &root);
    let id = panel.id();
    work::long(
        move || at.git(&root)?.init(&root, at.policy).map(drop),
        move |result| {
            with_panel(id, |panel| {
                if let Some(Err(error)) = &result {
                    panel.state().phase = Phase::Failed(super::text::problem(error).message);
                    panel.show_phase();
                }
                panel.start_refresh();
            });
        },
    );
}

/// Shows git's or a hook's output of the problem on view.
pub(crate) fn show_problem_output(panel: &GitPanel) {
    let Some(problem) = panel.read().notice.shown().cloned() else {
        return;
    };
    let (Some(output), Some(window)) = (problem.output, panel.controller().and_then(|c| c.window())) else {
        return;
    };
    sheets::output(&window, &problem.message, &output);
}

/// Opens those of `files` in `workspace` that are still there.
pub(crate) fn open_there(workspace: Workspace, files: Vec<PathBuf>) {
    if files.is_empty() {
        return;
    }
    let window = workspace.id();
    ide_ui_common::disk::asked(
        &ide_core::lane::READS,
        "looking for the files to open",
        move || files.into_iter().filter(|file| file.is_file()).collect(),
        move |there: Vec<PathBuf>| {
            let Some(workspace) = Workspace::open(window) else {
                return;
            };
            for file in there {
                workspace.open_file(&file);
            }
        },
    );
}
