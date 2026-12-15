//! What the Git panel does with the working tree and its branches: staging, discarding, opening files and diffs,
//! switching and making branches and worktrees, carrying on or abandoning a merge or rebase; and what every git
//! command of the panel shares: one runs at a time, and a problem it meets shows above the list.

use ide_ui_common::workspace_host::Files;
use std::path::PathBuf;

use ide_git::Repository;
use objc2::runtime::{AnyObject, Sel};
use objc2::{Message, sel};
use objc2_app_kit::NSMenuItem;
use objc2_foundation::NSFileManager;
use splat_i18n::{t, tf};

use super::model::{Busy, Phase, Task};
use super::model::{FileRow, Mark, RowKey, Section};
use super::panel::{GitPanel, with_panel};
use super::progress::{NEW_BRANCH_TAG, NEW_WORKTREE_TAG};
use super::text::Problem;
use super::{sheets, work};
use ide_ui_common::util::ns;

impl GitPanel {
    fn rows(&self, keys: &[RowKey], section: Section) -> Vec<FileRow> {
        let state = self.read();
        keys.iter()
            .filter_map(|key| match key {
                RowKey::File(s, path) if *s == section => state.model.file(*s, path).cloned(),
                _ => None,
            })
            .collect()
    }

    pub(crate) fn stage(&self, keys: Vec<RowKey>) {
        let paths: Vec<PathBuf> = self
            .rows(&keys, Section::Changes)
            .iter()
            .map(|r| r.path().to_path_buf())
            .collect();
        if !paths.is_empty() {
            self.run_local(move |repo| repo.stage(&paths));
        }
    }

    pub(crate) fn unstage(&self, keys: Vec<RowKey>) {
        let mut paths = vec![];
        for row in self.rows(&keys, Section::Staged) {
            paths.extend(row.from().map(std::path::Path::to_path_buf));
            paths.push(row.path().to_path_buf());
        }
        if !paths.is_empty() {
            self.run_local(move |repo| repo.unstage(&paths));
        }
    }

    /// Stages files whose conflicts the user resolved, which tells git they are done.
    pub(crate) fn resolve(&self, keys: Vec<RowKey>) {
        let paths: Vec<PathBuf> = self
            .rows(&keys, Section::Conflicts)
            .iter()
            .map(|r| r.path().to_path_buf())
            .collect();
        resolve_paths(self, paths);
    }

    pub(crate) fn stage_all(&self) {
        self.run_local(Repository::stage_all);
    }

    pub(crate) fn unstage_all(&self) {
        self.run_local(Repository::unstage_all);
    }

    /// Space: stages what is unstaged and unstages what is staged; on a section's row, all of its files, as the
    /// section's button does.
    pub(crate) fn toggle_stage(&self, keys: Vec<RowKey>) {
        match keys.as_slice() {
            [RowKey::Section(Section::Changes)] => return self.stage_all(),
            [RowKey::Section(Section::Staged)] => return self.unstage_all(),
            _ => {}
        }
        let (staged, other): (Vec<RowKey>, Vec<RowKey>) = keys
            .into_iter()
            .partition(|k| matches!(k, RowKey::File(Section::Staged, _)));
        if !other.is_empty() {
            self.stage(other);
        }
        if !staged.is_empty() {
            self.unstage(staged);
        }
    }

    /// Asks, then drops unstaged changes and moves untracked files to the Trash.
    pub(crate) fn discard(&self, keys: Vec<RowKey>) {
        let rows: Vec<FileRow> = self
            .rows(&keys, Section::Changes)
            .into_iter()
            .filter(|r| r.mark != Mark::Conflict)
            .collect();
        let (Some(first), Some(window)) = (rows.first(), self.controller().and_then(|c| c.window())) else {
            return;
        };
        let (message, info, action) = discard_texts(first, &rows);
        let id = self.id();
        sheets::confirm(&window, &message, info, action, move || {
            with_panel(id, |panel| panel.discard_confirmed(rows));
        });
    }

    fn discard_confirmed(&self, rows: Vec<FileRow>) {
        let Some(root) = self.repo().map(|r| r.root().to_path_buf()) else {
            return;
        };
        let (untracked, tracked): (Vec<FileRow>, Vec<FileRow>) = rows.into_iter().partition(FileRow::untracked);
        let manager = NSFileManager::defaultManager();
        for row in &untracked {
            let url = objc2_foundation::NSURL::fileURLWithPath(&ns(&root.join(row.path()).to_string_lossy()));
            if let Err(error) = manager.trashItemAtURL_resultingItemURL_error(&url, None) {
                self.set_problem(Some(Problem::plain(tf(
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
            self.start_refresh();
        } else {
            self.run_local(move |repo| repo.discard(&paths));
        }
    }

    pub(crate) fn open(&self, keys: Vec<RowKey>) {
        #[cfg(feature = "worktrees")]
        self.open_tree_files(&keys);
        self.history().open_files(self, &keys);
        let (Some(controller), Some(repo)) = (self.controller(), self.repo()) else {
            return;
        };
        for key in keys {
            if let RowKey::File(_, path) = key {
                let full = repo.root().join(path);
                if full.is_file() {
                    controller.open_file(&full);
                }
            }
        }
    }

    pub(crate) fn show_diff(&self, key: &RowKey, preview: bool) {
        #[cfg(feature = "worktrees")]
        if let RowKey::WorktreeFile(tree, file) = key {
            return self.show_tree_diff(tree, file, preview);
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
        let Some(shared) = self.shared() else { return };
        if self.read().model.file(*section, path).is_some_and(FileRow::is_folder) {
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

    /// Runs the row action `action` on `keys`, as its button or menu item would.
    pub(crate) fn run_row_action(&self, action: Sel, keys: Vec<RowKey>) {
        #[cfg(feature = "worktrees")]
        if self.run_tree_action(action, &keys) {
            return;
        }
        if action == sel!(ideGitStage:) {
            self.stage(keys);
        } else if action == sel!(ideGitUnstage:) {
            self.unstage(keys);
        } else if action == sel!(ideGitDiscard:) {
            self.discard(keys);
        } else if action == sel!(ideGitOpen:) {
            self.open(keys);
        } else if action == sel!(ideGitResolve:) {
            self.resolve(keys);
        } else if action == sel!(ideGitDiff:)
            && let Some(key) = keys.first()
        {
            self.show_diff(key, false);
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
        {
            let mut state = self.state();
            if state.busy.is_some() || state.phase != Phase::Ready {
                return false;
            }
            state.busy = Some(Busy { task, cancel });
            state.problem = None;
        }
        self.update_busy();
        self.show_problem();
        true
    }

    pub(super) fn end(&self) {
        self.state().busy = None;
        self.update_busy();
    }

    /// The branch popup: switches to the chosen branch, or asks for a new one.
    pub(crate) fn branch_chosen(&self, sender: Option<&AnyObject>) {
        let item = sender
            .and_then(|s| s.downcast_ref::<objc2_app_kit::NSPopUpButton>())
            .and_then(|popup| popup.selectedItem())
            .or_else(|| sender.and_then(|s| s.downcast_ref::<NSMenuItem>()).map(|i| i.retain()));
        let Some(item) = item else { return };
        if item.tag() == NEW_BRANCH_TAG {
            self.update_header();
            self.new_branch();
            return;
        }
        if item.tag() == NEW_WORKTREE_TAG {
            self.update_header();
            self.new_worktree();
            return;
        }
        let name = item
            .representedObject()
            .and_then(|o| o.downcast::<objc2_foundation::NSString>().ok())
            .map(|s| s.to_string());
        let current = self.read().branch.head.clone();
        match name {
            Some(name) if Some(&name) != current.as_ref() => self.switch_to(name),
            _ => self.update_header(),
        }
    }

    fn switch_to(&self, name: String) {
        let Some(repo) = self.repo() else { return };
        if !self.begin(Task::Switch, None) {
            self.update_header();
            return;
        }
        let id = self.id();
        work::long(
            move || repo.switch_branch(&name),
            move |result| {
                with_panel(id, |panel| {
                    let refused = !matches!(result, Some(Ok(())));
                    panel.remote().done(panel, result);
                    // A refused switch leaves nothing for the refresh to redraw, so the popup would keep the branch picked.
                    if refused {
                        panel.update_header();
                    }
                })
            },
        );
    }

    pub(crate) fn new_branch(&self) {
        let Some(window) = self.controller().and_then(|c| c.window()) else {
            return;
        };
        let id = self.id();
        let info = t("Er beginnt beim aktuellen Commit, und Git wechselt gleich zu ihm.");
        sheets::branch_name(&window, t("Neuer Branch"), info, move |name| {
            with_panel(id, |panel| {
                let Some(repo) = panel.repo() else { return };
                if !panel.begin(Task::Switch, None) {
                    return;
                }
                work::long(
                    move || repo.switch_to_new_branch(&name, None),
                    move |result| with_panel(id, |panel| panel.remote().done(panel, result)),
                );
            });
        });
    }

    /// Asks for a branch, makes a worktree for it beside the repository and opens that as a workspace of its own.
    pub(crate) fn new_worktree(&self) {
        let (Some(window), Some(repo)) = (self.controller().and_then(|c| c.window()), self.repo()) else {
            return;
        };
        let id = self.id();
        let info =
            t("Er bekommt einen neuen Branch ab dem aktuellen Commit und öffnet sich als eigener Arbeitsbereich.");
        sheets::branch_name(&window, t("Neuer Worktree"), info, move |name| {
            with_panel(id, |panel| {
                let path = worktree_path(repo.root(), &name);
                if !panel.begin(Task::Worktree, None) {
                    return;
                }
                work::long(
                    move || {
                        repo.add_worktree(&path, &name, None)
                            .map(|tree| tree.root().to_path_buf())
                    },
                    move |result| with_panel(id, |panel| panel.worktree_added(result)),
                );
            });
        });
    }

    fn worktree_added(&self, result: Option<ide_git::Result<PathBuf>>) {
        self.end();
        match result {
            Some(Ok(path)) => crate::host::host().open_workspace(&path),
            Some(Err(error)) => self.report(&error),
            None => self.set_problem(Some(Problem::plain(t("Git ist unerwartet abgebrochen.")))),
        }
        self.start_refresh();
    }

    /// Carries on the merge or rebase once its conflicts are resolved.
    pub(crate) fn continue_operation(&self) {
        let Some(repo) = self.repo() else { return };
        if !self.begin(Task::Continue, None) {
            return;
        }
        let id = self.id();
        work::long(
            move || repo.continue_operation(),
            move |result| with_panel(id, |panel| panel.remote().done(panel, result)),
        );
    }

    /// Asks, then abandons the merge or rebase and puts back the state before it.
    pub(crate) fn abort_operation(&self) {
        let operation = self.read().operation;
        let (Some(operation), Some(window)) = (operation, self.controller().and_then(|c| c.window())) else {
            return;
        };
        let id = self.id();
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

    pub(crate) fn init_repository(&self) {
        let root = self.root().to_path_buf();
        let at = work::At::of(self.policy(), &root);
        let id = self.id();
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
    pub(crate) fn show_problem_output(&self) {
        let Some(problem) = self.read().problem.clone() else {
            return;
        };
        let (Some(output), Some(window)) = (problem.output, self.controller().and_then(|c| c.window())) else {
            return;
        };
        sheets::output(&window, &problem.message, &output);
    }
}

/// A folder for the worktree of `branch` beside the repository at `root`: the repository's name and the branch's, with
/// a number added while the folder is taken.
pub(crate) fn worktree_path(root: &std::path::Path, branch: &str) -> PathBuf {
    let parent = root.parent().unwrap_or(root);
    let repo = root
        .file_name()
        .map_or_else(|| "repo".into(), |name| name.to_string_lossy().into_owned());
    let branch: String = branch
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '.' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let base = format!("{repo}-{}", branch.trim_matches(['-', '.']));
    (1..)
        .map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") })
        .map(|name| parent.join(name))
        .find(|path| !path.exists())
        .unwrap_or_else(|| parent.join(base))
}

/// The question before discarding `rows`, `first` among them: its message, its explanation and the button's title.
fn discard_texts(first: &FileRow, rows: &[FileRow]) -> (String, &'static str, &'static str) {
    let name = first.path().display().to_string();
    let untracked = rows.iter().filter(|r| r.untracked()).count();
    let folders = rows.iter().any(FileRow::is_folder);
    match (rows.len(), untracked) {
        (1, 1) => (
            tf("„{}“ in den Papierkorb legen?", &[&name]),
            if folders {
                t("Der Ordner ist nicht versioniert; Git kann ihn und was darin liegt nicht wiederherstellen.")
            } else {
                t("Die Datei ist nicht versioniert; Git kann sie nicht wiederherstellen.")
            },
            t("In den Papierkorb legen"),
        ),
        (1, _) => (
            tf("Änderungen an „{}“ verwerfen?", &[&name]),
            t("Die nicht vorgemerkten Änderungen gehen verloren. Das lässt sich nicht widerrufen."),
            t("Verwerfen"),
        ),
        (n, _) if folders => (
            tf("Änderungen an {} Dateien und Ordnern verwerfen?", &[&n.to_string()]),
            t(
                "Nicht vorgemerkte Änderungen gehen verloren, nicht versionierte Dateien und Ordner kommen in den Papierkorb.",
            ),
            t("Verwerfen"),
        ),
        (n, _) => (
            tf("Änderungen an {} Dateien verwerfen?", &[&n.to_string()]),
            t("Nicht vorgemerkte Änderungen gehen verloren, nicht versionierte Dateien kommen in den Papierkorb."),
            t("Verwerfen"),
        ),
    }
}

/// Stages `paths`, files whose conflicts the user resolved or deleted, as [`GitPanel::resolve`] does.
pub(crate) fn resolve_paths(panel: &GitPanel, paths: Vec<PathBuf>) {
    if !paths.is_empty() {
        panel.run_local(move |repo| repo.stage(&paths));
    }
}

#[cfg(test)]
mod tests {
    use super::{FileRow, Mark, discard_texts, t, worktree_path};
    use ide_git::{EntryKind, FileState, StatusEntry};

    fn row(path: &str, kind: EntryKind, mark: Mark) -> FileRow {
        FileRow {
            entry: StatusEntry {
                path: path.into(),
                kind,
                index: FileState::Unmodified,
                worktree: FileState::Modified,
                submodule: None,
            },
            mark,
        }
    }

    #[test]
    fn discarding_an_untracked_folder_says_it_is_a_folder() {
        let folder = row("node_modules/", EntryKind::Untracked, Mark::Untracked);
        let file = row("new.txt", EntryKind::Untracked, Mark::Untracked);
        let changed = row("a.rs", EntryKind::Ordinary, Mark::Modified);
        let (_, info, _) = discard_texts(&folder, std::slice::from_ref(&folder));
        assert_eq!(
            info,
            t("Der Ordner ist nicht versioniert; Git kann ihn und was darin liegt nicht wiederherstellen.")
        );
        let (_, info, _) = discard_texts(&file, std::slice::from_ref(&file));
        assert_eq!(
            info,
            t("Die Datei ist nicht versioniert; Git kann sie nicht wiederherstellen.")
        );
        let several = [changed.clone(), folder.clone()];
        let (message, info, _) = discard_texts(&several[0], &several);
        assert_eq!(message, "Änderungen an 2 Dateien und Ordnern verwerfen?");
        assert_eq!(
            info,
            t(
                "Nicht vorgemerkte Änderungen gehen verloren, nicht versionierte Dateien und Ordner kommen in den Papierkorb."
            )
        );
        let (message, _, _) = discard_texts(&changed, &[changed.clone(), file]);
        assert_eq!(message, "Änderungen an 2 Dateien verwerfen?");
    }

    #[test]
    fn discarding_one_file_names_it() {
        let changed = row("a.rs", EntryKind::Ordinary, Mark::Modified);
        let (message, info, action) = discard_texts(&changed, std::slice::from_ref(&changed));
        assert_eq!(message, "Änderungen an „a.rs“ verwerfen?");
        assert_eq!(
            info,
            t("Die nicht vorgemerkten Änderungen gehen verloren. Das lässt sich nicht widerrufen.")
        );
        assert_eq!(action, t("Verwerfen"));
        let file = row("new.txt", EntryKind::Untracked, Mark::Untracked);
        let (message, _, action) = discard_texts(&file, std::slice::from_ref(&file));
        assert_eq!(message, "„new.txt“ in den Papierkorb legen?");
        assert_eq!(action, t("In den Papierkorb legen"));
    }

    #[test]
    fn a_worktree_name_keeps_only_letters_digits_and_inner_marks() {
        let scratch = ide_core::testing::scratch("worktree-name");
        let root = scratch.path().join("app");
        std::fs::create_dir_all(&root).unwrap();
        assert_eq!(worktree_path(&root, "./fix me."), scratch.path().join("app-fix-me"));
        assert_eq!(worktree_path(&root, "v1.2_rc"), scratch.path().join("app-v1.2_rc"));
    }

    #[test]
    fn a_worktree_goes_beside_the_repository_under_both_names() {
        let scratch = ide_core::testing::scratch("worktree-path");
        let dir = scratch.path();
        let root = dir.join("app");
        std::fs::create_dir_all(&root).unwrap();
        assert_eq!(worktree_path(&root, "feature/login"), dir.join("app-feature-login"));
        std::fs::create_dir_all(dir.join("app-topic")).unwrap();
        assert_eq!(worktree_path(&root, "topic"), dir.join("app-topic-2"));
    }
}
