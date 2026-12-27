//! What the Git panel does with a row, a merge or rebase that waits, and a folder without a repository; and what every
//! git command of the panel shares: one runs at a time, and a problem it meets shows above the list.

use std::path::Path;

use ide_git::{Picked, Repository};
use ide_ui_common::disk;
use objc2::runtime::Sel;
use objc2::sel;
use splat_i18n::t;

use super::model::{FileRow, Phase, RowKey, Section, Task};
use super::panel::GitPanel;
use super::text::Problem;
use super::{access, commit_actions, files, sheets, work};

impl GitPanel {
    /// Runs `operation` on the git lane, then reads the repository again.
    pub(crate) fn run_local(&self, operation: impl FnOnce(&Repository) -> ide_git::Result<()> + Send + 'static) {
        let Some(repo) = self.repo() else { return };
        let handle = self.handle();
        let queued = access::local(
            &self.repository(),
            move || operation(&repo),
            move |result| handle.with(|panel| panel.local_done(result)),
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

    pub(crate) fn open(&self, keys: Vec<RowKey>) {
        #[cfg(feature = "worktrees")]
        super::trees::open_files(self, &keys);
        self.history().open_files(self, &keys);
        let (Some(controller), Some(repo)) = (self.controller(), self.repo()) else {
            return;
        };
        let paths = keys.iter().filter_map(|key| match key {
            RowKey::File(_, path) => Some(repo.root().join(path)),
            _ => None,
        });
        files::open_there(controller, paths.collect());
    }

    /// Opens the diff of the uncommitted changes of `file`, those not staged first; whether it has any.
    pub(crate) fn show_changes_of(&self, file: &Path) -> bool {
        let Some(repo) = self.repo() else { return false };
        let (file, root) = (disk::real_path(file), disk::real_path(repo.root()));
        let Ok(path) = file.strip_prefix(&root) else {
            return false;
        };
        let section = [Section::Changes, Section::Conflicts, Section::Staged]
            .into_iter()
            .find(|section| self.read().model.file(*section, path).is_some());
        if let Some(section) = section {
            self.show_diff(&RowKey::File(section, path.to_path_buf()), false);
        }
        section.is_some()
    }

    pub(crate) fn show_diff(&self, key: &RowKey, preview: bool) {
        #[cfg(feature = "worktrees")]
        if let RowKey::WorktreeFile(tree, file) = key {
            return super::trees::show_diff(self, tree, file, preview);
        }
        if let RowKey::CommitFile(hash, file) = key {
            return self.history().show_diff(self, hash, file, preview);
        }
        if let RowKey::StashFile(hash, file) = key {
            return self.stashes().show_diff(self, hash, file, preview);
        }
        let (Some(controller), Some(repo), RowKey::File(section, path)) = (self.controller(), self.repo(), key) else {
            return;
        };
        let Some(app) = self.app() else { return };
        if self.read().model.file(*section, path).is_some_and(FileRow::is_folder) {
            return;
        }
        super::diff::show(
            &app,
            &controller,
            repo.root(),
            path,
            *section == Section::Staged,
            preview,
        );
    }

    /// Carries on the merge or rebase once its conflicts are resolved.
    pub(crate) fn continue_operation(&self) {
        let Some(repo) = self.repo() else { return };
        if !self.begin(Task::Continue, None) {
            return;
        }
        let handle = self.handle();
        work::long(
            move || repo.continue_operation(),
            move |result| {
                let over = t("Nach dem Lösen der Konflikte bleibt nichts zu committen. Der Vorgang ist beendet.");
                let nothing = matches!(result, Some(Ok(Picked::Nothing))).then(|| over.to_string());
                handle.with(|panel| commit_actions::finish(panel, result, nothing));
            },
        );
    }

    /// Asks, then abandons the merge or rebase and puts back the state before it.
    pub(crate) fn abort_operation(&self) {
        let operation = self.read().operation;
        let (Some(operation), Some(window)) = (operation, self.controller().and_then(|c| c.window())) else {
            return;
        };
        let handle = self.handle();
        sheets::confirm(
            &window,
            super::progress::abort_question(operation),
            t("Git stellt den Stand von vorher wieder her; deine bisherigen Konfliktlösungen gehen verloren."),
            t("Vorgang abbrechen"),
            move || {
                handle.with(|panel| {
                    if panel.read().operation != Some(operation) {
                        panel.set_problem(Some(Problem::plain(another_operation())));
                        return;
                    }
                    let Some(repo) = panel.repo() else { return };
                    if !panel.begin(Task::Abort, None) {
                        return;
                    }
                    let handle = panel.handle();
                    work::long(
                        move || repo.destructive().abort_operation(),
                        move |result| handle.with(|panel| panel.remote().done(panel, result)),
                    );
                });
            },
        );
    }

    pub(crate) fn init_repository(&self) {
        let root = self.root().to_path_buf();
        let at = access::at(self.policy(), &root);
        let handle = self.handle();
        work::long(
            move || at.git(&root)?.init(&root, at.policy).map(drop),
            move |result| {
                handle.with(|panel| {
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
    pub(crate) fn show_problem_output(&self) {
        let Some(problem) = self.read().notice.shown().cloned() else {
            return;
        };
        let (Some(output), Some(window)) = (problem.output, self.controller().and_then(|c| c.window())) else {
            return;
        };
        sheets::output(&window, &problem.message, &output);
    }

    /// Runs the row action `action` on `keys`, as its button or menu item would.
    pub(crate) fn run_row_action(&self, action: Sel, keys: Vec<RowKey>) {
        #[cfg(feature = "worktrees")]
        if super::trees::run_action(self, action, &keys) {
            return;
        }
        if action == sel!(ideGitStage:) {
            self.stage(&keys);
        } else if action == sel!(ideGitUnstage:) {
            self.unstage(&keys);
        } else if action == sel!(ideGitDiscard:) {
            self.discard(&keys);
        } else if action == sel!(ideGitOpen:) {
            self.open(keys);
        } else if action == sel!(ideGitResolve:) {
            self.resolve(&keys);
        } else if action == sel!(ideGitDiff:)
            && let Some(key) = keys.first()
        {
            self.show_diff(key, false);
        } else if action == sel!(ideGitFileHistory:)
            && let Some(key) = keys.first()
        {
            super::file_history::show_of(self, key);
        } else if action == sel!(ideGitApplyStash:) {
            self.stashes().apply(self, &keys, ide_git::Unstash::Apply);
        } else if action == sel!(ideGitPopStash:) {
            self.stashes().apply(self, &keys, ide_git::Unstash::Pop);
        } else if action == sel!(ideGitDropStash:) {
            self.stashes().delete(self, &keys);
        } else {
            self.history().run_action(self, action, &keys);
        }
    }
}

/// Why nothing was aborted when what the user was asked about is over by the time of the answer.
pub(crate) fn another_operation() -> &'static str {
    t("Der Vorgang läuft so nicht mehr; es wurde nichts abgebrochen.")
}
