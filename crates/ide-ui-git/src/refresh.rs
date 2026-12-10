//! The Git panel's controller for what it shows: building it for a workspace, reading git on the git lane when the
//! folder changed, handing the result to the model and bringing the views in line.

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use ide_git::{Git, Policy, Status, StatusOptions};

use super::model::{Loaded, Model, Phase, RowKey, Section};
use super::panel::{GitPanel, with_panel};
use super::text::{Problem, problem};
use super::work;
use ide_ui_common::util::main_after;
use ide_ui_common::workspace_host::{Trust, Workspace};

/// How long changes on disk gather before the panel reads git again.
const DEBOUNCE: Duration = Duration::from_millis(300);

/// How often the ages of the commits on view are said again.
const AGE_INTERVAL: Duration = Duration::from_secs(60);

/// What the panel and its diffs ask `git status` for. Git's own `status.showUntrackedFiles=no` is not followed, since
/// "Alle vormerken" stages untracked files all the same.
pub(crate) fn status_options() -> StatusOptions {
    StatusOptions {
        untracked: crate::host::style().untracked,
        ignored: false,
    }
}

/// When the panel reads git: changes on disk on view once they settled, others once something of the panel shows,
/// one read at a time; and the ages of the commits, said again every minute while the page shows.
#[derive(Default)]
pub(crate) struct Watch {
    /// A read waits for changes on disk to settle.
    scheduled: Cell<bool>,
    running: Cell<bool>,
    /// A read was asked for while one ran, and follows it.
    again: Cell<bool>,
    /// Git changed something while nothing of the panel showed, so it reads git again once something does.
    unread: Cell<bool>,
    /// Whether the ages of the commits are said again every minute, which only a panel on view does.
    ages: Cell<bool>,
}

impl Watch {
    /// Something changed on disk: git is read again where the panel or its branch shows, else once it does.
    pub(crate) fn changed(&self, panel: &GitPanel) {
        if !crate::host::style().on_demand || panel.on_view() {
            self.schedule(panel);
        } else {
            self.unread.set(true);
        }
    }

    /// Reads git if something changed since the panel last showed.
    pub(crate) fn read_if_unread(&self, panel: &GitPanel) {
        if self.unread.replace(false) {
            self.start(panel);
        }
    }

    /// Reads git again once changes on disk have settled.
    fn schedule(&self, panel: &GitPanel) {
        if self.schedule_once() {
            let id = panel.id();
            main_after(DEBOUNCE, move || with_panel(id, GitPanel::start_refresh));
        }
    }

    /// Notes that a read waits for changes on disk to settle; whether it has to be scheduled, which it does not while
    /// one waits already.
    fn schedule_once(&self) -> bool {
        !self.scheduled.replace(true)
    }

    /// Reads git now, or right after the read that is running.
    pub(crate) fn start(&self, panel: &GitPanel) {
        if !self.begin_read() {
            return;
        }
        let limit = panel.read().history_limit();
        let root = panel.root().to_path_buf();
        let at = work::At::of(panel.policy(), &root);
        let status = status_options();
        let id = panel.id();
        let queued = work::local(
            move || load(&root, &at, status, limit),
            move |loaded| with_panel(id, |panel| panel.watch().loaded(panel, loaded)),
        );
        if !queued {
            self.running.set(false);
            self.schedule(panel);
        }
    }

    /// Notes that a read starts now; false while one runs, after which another one follows.
    fn begin_read(&self) -> bool {
        self.scheduled.set(false);
        if self.running.get() {
            self.again.set(true);
            return false;
        }
        self.running.set(true);
        true
    }

    /// The read that waited for changes to settle does not start.
    fn give_up(&self) {
        self.scheduled.set(false);
    }

    /// The read is over; whether another one was asked for while it ran.
    fn read_over(&self) -> bool {
        self.running.set(false);
        self.again.take()
    }

    fn loaded(&self, panel: &GitPanel, loaded: Option<Loaded>) {
        let again = self.read_over();
        let loaded =
            loaded.unwrap_or_else(|| Loaded::Failed(Problem::plain(splat_i18n::t("Git ist unerwartet abgebrochen."))));
        let (before, lines) = {
            let state = panel.read();
            (state.branch.commit.clone(), state.lines)
        };
        let changed = panel.state().apply(loaded);
        if changed {
            panel.show_phase();
        } else if panel.read().lines != lines {
            panel.report_count();
        }
        let moved = {
            let state = panel.read();
            state.branch.commit != before && state.repo.is_some()
        };
        if moved && matches!(crate::host::host().place(panel.root()), ide_git::Where::There(_)) {
            // A server's `.git` has no watcher on this Mac, so the editors hear of a new commit from here.
            crate::host::host().head_moved(panel.root());
        }
        if again {
            self.schedule(panel);
        }
        let Some(state) = panel.shared() else { return };
        #[cfg(feature = "worktrees")]
        if let Some(controller) = panel.controller()
            && panel.read().phase == Phase::Ready
        {
            let trees = panel.read().model.worktrees.clone();
            super::diff::follow_trees(&state, &controller, &trees);
        }
        super::diff::refresh_for(&state, panel.root());
    }

    /// The page came into view: git is read where it changed meanwhile, and the commits' ages are said again from now
    /// on.
    pub(crate) fn came_into_view(&self, panel: &GitPanel) {
        self.read_if_unread(panel);
        if !self.ages.replace(true) {
            self.schedule_ages(panel);
        }
    }

    /// The views went, and with them the commits' ages, until the page comes into view again.
    pub(crate) fn release(&self) {
        self.ages.set(false);
    }

    /// Says the ages of the commits again every `AGE_INTERVAL` while the panel shows; on demand the timer stops with the
    /// first turn that finds it out of view, and its coming into view starts it again.
    fn schedule_ages(&self, panel: &GitPanel) {
        let id = panel.id();
        main_after(AGE_INTERVAL, move || {
            with_panel(id, |panel| {
                let watch = panel.watch();
                if watch.refresh_ages(panel) || !crate::host::style().on_demand {
                    watch.schedule_ages(panel);
                } else {
                    watch.ages.set(false);
                }
            });
        });
    }

    /// Reloads the commit rows, whose views compute their age when they are made; whether the panel shows.
    pub(crate) fn refresh_ages(&self, panel: &GitPanel) -> bool {
        let Some(ui) = panel.ui() else { return false };
        let page = &ui.page;
        let showing = page.window().is_some_and(|w| w.isVisible()) && !page.isHiddenOrHasHiddenAncestor();
        if !showing {
            return false;
        }
        if !panel.read().model.commits.is_empty() {
            let item = panel.item_for(&RowKey::Section(Section::Commits));
            // SAFETY: The item is one the data source hands to this view, kept alive by the panel.
            unsafe { ui.outline.reloadItem_reloadChildren(Some(&item), true) };
        }
        true
    }
}

impl GitPanel {
    /// The panel of `workspace`, built for its base path the first time and reading the repository from then on.
    pub(crate) fn attach(shared: &Rc<crate::State>, workspace: &Workspace) -> Option<objc2::rc::Retained<GitPanel>> {
        if let Some(panel) = shared.panels.of(*workspace) {
            return Some(panel);
        }
        let root = workspace.project_root()?;
        let root = root.canonicalize().unwrap_or(root);
        let panel = GitPanel::new(workspace.mtm(), shared, workspace, root);
        shared.panels.insert(panel.id(), panel.clone());
        panel.start_refresh();
        Some(panel)
    }

    /// How git may treat the workspace's repository: neutralised unless the user trusts the workspace.
    pub(crate) fn policy(&self) -> Policy {
        self.controller()
            .map_or(Policy::Untrusted, |workspace| policy_of(&workspace, self.root()))
    }

    /// The trust in the workspace changed: the repository is found again under the new policy before git runs there.
    pub(crate) fn trust_changed(&self) {
        let mut state = self.state();
        if state.repo.as_ref().is_some_and(|repo| repo.policy() != self.policy()) {
            state.repo = None;
        }
        drop(state);
        if let Some(ui) = self.ui() {
            ui.untrusted.setHidden(self.policy() == Policy::Trusted);
        }
        self.start_refresh();
    }

    /// Reads git now, or right after the read that is running; nothing where the app starts no git without the user's
    /// trust.
    pub(crate) fn start_refresh(&self) {
        if self.policy() == Policy::Untrusted && !crate::host::style().runs_untrusted {
            self.watch().give_up();
            {
                let mut state = self.state();
                state.phase = Phase::Untrusted;
                state.repo = None;
            }
            return self.show_phase();
        }
        self.watch().start(self);
    }

    /// Puts every view in line with the state, as far as they are built, and the toolbars and the sidebar's count.
    pub(crate) fn show_phase(&self) {
        let phase = self.read().phase.clone();
        if let Some(ui) = self.ui() {
            ui.show_phase(self, &phase);
            ui.untrusted.setHidden(self.policy() == Policy::Trusted);
        }
        if phase == Phase::Ready
            && let Some(ui) = self.ui()
        {
            self.update_header();
            self.list().reload(self);
            self.update_busy();
            ui.show_banner(&self.read());
            self.show_problem();
        }
        self.refresh_toolbar();
        self.report_count();
    }

    /// Tells the host the count of changed files, which is also how it learns of a new branch or line count.
    pub(crate) fn report_count(&self) {
        let count = self.read().model.changed_files();
        if let Some(controller) = self.controller() {
            crate::host::host().set_change_count(controller.id(), count);
        }
    }

    /// Shows `problem` above the list, or hides it.
    pub(crate) fn set_problem(&self, problem: Option<Problem>) {
        self.state().problem = problem;
        self.show_problem();
    }

    /// Shows the problem the state holds above the list, or hides it.
    pub(crate) fn show_problem(&self) {
        let problem = self.read().problem.clone();
        if let Some(ui) = self.ui() {
            ui.show_problem(problem.as_ref());
        }
    }

    pub(crate) fn report(&self, error: &ide_git::Error) {
        if matches!(error, ide_git::Error::Cancelled) {
            return;
        }
        let problem = problem(error);
        let hook = problem.hook;
        self.set_problem(Some(problem));
        if hook {
            self.show_problem_output();
        }
    }
}

/// Everything the panel shows, with up to `limit` commits, read on the git lane as `at` says, and its rows and graph.
fn load(root: &Path, at: &work::At, status: StatusOptions, limit: usize) -> Loaded {
    let Some(git) = work::git() else { return Loaded::NoGit };
    let Some(git) = git.at(&at.place) else {
        return Loaded::WaitsForServer;
    };
    read(&git, root, at.policy, status, limit)
}

fn read(git: &Git, root: &Path, policy: Policy, status: StatusOptions, limit: usize) -> Loaded {
    if git.program().is_none() {
        return Loaded::NoGit;
    }
    let repo = match git.discover(root, policy) {
        Ok(repo) => repo,
        Err(ide_git::Error::NotARepository { .. }) => return Loaded::NotRepository,
        Err(ide_git::Error::GitMissing) => return Loaded::NoGit,
        Err(error) => return Loaded::Failed(problem(&error)),
    };
    let status = match repo.status(status) {
        Ok(status) => status,
        Err(error) => return Loaded::Failed(problem(&error)),
    };
    let branches = repo.branches().unwrap_or_default();
    let lines = ide_git::uncommitted_lines(&repo).ok();
    let log = repo
        .history(limit, status.branch.upstream.as_deref())
        .unwrap_or_default();
    let operation = repo.operation().unwrap_or(None);
    // A remote workspace has no worktrees of its own yet (phase 16).
    #[cfg(feature = "worktrees")]
    let worktrees = if git.is_there() {
        Vec::new()
    } else {
        crate::worktrees::read(git, &repo, root, &branches)
    };
    #[cfg(not(feature = "worktrees"))]
    let worktrees = Vec::new();
    let stashes = repo.stashes().unwrap_or_default();
    let model = Box::new(Model::new(&status, log, worktrees, stashes, limit));
    // The rows hold what the panel shows; the entries, which a large tree has by the thousand, stay off the main thread.
    let status = Status {
        entries: Vec::new(),
        ..status
    };
    Loaded::Ready {
        stash_apply: repo.stash_apply().unwrap_or(None).map(Box::new),
        repo,
        status: Box::new(status),
        branches,
        lines,
        model,
        operation,
    }
}

/// How git may treat the repository at `root` of `workspace`: neutralised unless the user trusts it; a closed
/// workspace counts as untrusted. In a remote workspace of an app that runs no git without trust, the user's yes to
/// running programs on the server is that trust (E209).
pub(crate) fn policy_of(workspace: &Workspace, root: &Path) -> Policy {
    if !crate::host::style().runs_untrusted && crate::host::host().place(root).is_remote() {
        return Policy::Trusted;
    }
    if workspace.load().is_some_and(|w| w.is_trusted()) {
        Policy::Trusted
    } else {
        Policy::Untrusted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_is_scheduled_once_until_it_starts() {
        let watch = Watch::default();
        assert!(watch.schedule_once());
        assert!(!watch.schedule_once());
        assert!(watch.begin_read());
        assert!(watch.schedule_once());
    }

    #[test]
    fn a_read_asked_for_while_one_runs_follows_it() {
        let watch = Watch::default();
        assert!(watch.begin_read());
        assert!(!watch.begin_read());
        assert!(watch.read_over());
        assert!(!watch.read_over());
    }

    #[test]
    fn a_read_the_trust_forbids_can_be_scheduled_again() {
        let watch = Watch::default();
        assert!(watch.schedule_once());
        watch.give_up();
        assert!(watch.schedule_once());
    }

    #[test]
    fn an_untracked_folder_is_one_row_however_many_files_it_holds() {
        let scratch = ide_core::testing::scratch("git-panel-untracked");
        let root = scratch.join("repo");
        let home = scratch.join("home");
        std::fs::create_dir_all(root.join("node_modules/a/b")).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let environment = vec![
            ("PATH".to_string(), "/usr/bin:/bin".to_string()),
            ("HOME".to_string(), home.to_string_lossy().into_owned()),
            ("GIT_CONFIG_GLOBAL".to_string(), "/dev/null".to_string()),
            ("GIT_CONFIG_NOSYSTEM".to_string(), "1".to_string()),
        ];
        let made = std::process::Command::new("/usr/bin/git")
            .args(["init", "--quiet"])
            .current_dir(&root)
            .env_clear()
            .envs(environment.clone())
            .status()
            .unwrap();
        assert!(made.success());
        for n in 0..50 {
            std::fs::write(root.join(format!("node_modules/a/b/{n}.js")), "x").unwrap();
        }
        std::fs::write(root.join("top.txt"), "x").unwrap();
        let git = Git::new(&ide_process::Supervisor::new(), environment);
        let status = StatusOptions {
            untracked: ide_git::Untracked::Folders,
            ignored: false,
        };
        let Loaded::Ready { model, .. } = read(&git, &root, Policy::Untrusted, status, 10) else {
            panic!("the panel did not read the repository");
        };
        let rows: Vec<&Path> = model.changes.iter().map(|row| row.path()).collect();
        assert_eq!(rows, [Path::new("node_modules/"), Path::new("top.txt")]);
        assert!(model.changes[0].is_folder() && !model.changes[1].is_folder());
    }

    #[test]
    fn a_read_that_changes_nothing_still_gives_back_the_repository_a_change_of_trust_dropped() {
        let scratch = ide_core::testing::scratch("git-panel-trust");
        let root = scratch.join("repo");
        std::fs::create_dir_all(&root).unwrap();
        let environment = vec![
            ("PATH".to_string(), "/usr/bin:/bin".to_string()),
            ("HOME".to_string(), scratch.to_string_lossy().into_owned()),
            ("GIT_CONFIG_GLOBAL".to_string(), "/dev/null".to_string()),
            ("GIT_CONFIG_NOSYSTEM".to_string(), "1".to_string()),
        ];
        let made = std::process::Command::new("/usr/bin/git")
            .args(["init", "--quiet"])
            .current_dir(&root)
            .env_clear()
            .envs(environment.clone())
            .status()
            .unwrap();
        assert!(made.success());
        let git = Git::new(&ide_process::Supervisor::new(), environment);
        let mut state = crate::model::State::default();
        state.apply(read(&git, &root, Policy::Untrusted, StatusOptions::default(), 10));
        assert_eq!(state.phase, Phase::Ready);
        state.repo = None;
        assert!(!state.apply(read(&git, &root, Policy::Trusted, StatusOptions::default(), 10)));
        assert_eq!(
            state.repo.as_ref().map(ide_git::Repository::policy),
            Some(Policy::Trusted)
        );
    }
}
