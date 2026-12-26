//! The Git panel's controller for what it shows: building it for a workspace, reading git on the git lane when the
//! folder changed, handing the result to the model and bringing the views in line.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use ide_git::Policy;

use super::access;
use super::host::with_panel;
use super::model::{Loaded, Phase, RowKey, Section};
use super::panel::GitPanel;
use super::text::{Problem, problem};
use super::watch::{Pending, Since, Watch, load};
use super::work::{self, Source};
use ide_ui_common::reading::{Ended, Ticket};
use ide_ui_common::util::main_after;
use ide_ui_common::workspace_host::Workspace;

/// How long changes on disk gather before the panel reads git again.
const DEBOUNCE: Duration = Duration::from_millis(300);

/// How often the ages of the commits on view are said again.
const AGE_INTERVAL: Duration = Duration::from_secs(60);

impl Watch {
    /// Something changed on disk: git is read again where the panel or its branch shows, else once it does.
    pub(crate) fn changed(&self, panel: &GitPanel) {
        *self.pending.borrow_mut() = Pending::Everything;
        self.changed_on_disk(panel);
    }

    /// Only `files` changed on disk, nothing in `.git` and no folder: the next read asks git about them alone.
    pub(crate) fn files_changed(&self, panel: &GitPanel, files: &[PathBuf]) {
        self.pending.borrow_mut().add(files);
        self.changed_on_disk(panel);
    }

    fn changed_on_disk(&self, panel: &GitPanel) {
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
            main_after(DEBOUNCE, move || with_panel(id, refresh_changed));
        }
    }

    /// Reads git now, or right after the read that is running.
    pub(crate) fn start(&self, panel: &GitPanel) {
        let root = panel.root().to_path_buf();
        let at = access::at(panel.policy(), &root);
        let Some(ticket) = self.begin_read(at.source(&root)) else {
            return;
        };
        let newest = panel.read().newest();
        let status = access::status_options();
        let id = panel.id();
        let since = Since {
            pending: self.pending.replace(Pending::Files(BTreeSet::new())),
            base: self.base.clone(),
        };
        let queued = work::local(
            move || load(&root, &at, status, newest, &since),
            move |loaded| with_panel(id, |panel| panel.watch().loaded(panel, &ticket, loaded)),
        );
        if !queued {
            self.drop_read();
            self.schedule(panel);
        }
    }

    fn loaded(&self, panel: &GitPanel, ticket: &Ticket<Source>, loaded: Option<Loaded>) {
        let now = access::at(panel.policy(), panel.root()).source(panel.root());
        let ended = self.reading.borrow_mut().end_at(ticket, now);
        let again = match ended {
            Ended::Current { again } => again,
            Ended::Stale if self.reading.borrow().is_running() => return,
            Ended::Stale => return panel.start_refresh(),
        };
        let loaded = loaded.unwrap_or_else(|| {
            self.read_everything();
            Loaded::Failed(Problem::plain(splat_i18n::t("Git ist unerwartet abgebrochen.")))
        });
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
        super::file_history::refresh_for(&state, panel.root());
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
            let commits = RowKey::Section(Section::Commits);
            panel.list().tree().reload_below(&ui.outline, &commits);
        }
        true
    }
}

impl GitPanel {
    /// The panel of `workspace`, built for its base path the first time and reading the repository from then on.
    pub(crate) fn attach(state: &Rc<crate::State>, workspace: &Workspace) -> Option<objc2::rc::Retained<GitPanel>> {
        if let Some(panel) = state.panels.of(*workspace) {
            return Some(panel);
        }
        let root = workspace.project_root()?;
        let root = ide_ui_common::disk::real_path(&root);
        let scope = super::graph_scope::kept(&root);
        let panel = GitPanel::new(workspace.mtm(), state.panels.next_id(), &state.shared, workspace, root);
        panel.state().choose_scope(scope);
        state.panels.insert(panel.id(), panel.clone());
        panel.start_refresh();
        Some(panel)
    }

    /// How git may treat the workspace's repository: neutralised unless the user trusts the workspace.
    pub(crate) fn policy(&self) -> Policy {
        self.controller().map_or(Policy::Untrusted, |workspace| {
            access::policy_of(&workspace, self.root())
        })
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
        self.watch().drop_read();
        self.start_refresh();
    }

    /// Reads git now, or right after the read that is running; nothing where the app starts no git without the user's
    /// trust.
    pub(crate) fn start_refresh(&self) {
        self.watch().read_everything();
        refresh_changed(self);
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
            super::branches::update_header(self);
            self.list().reload(self);
            self.update_busy();
            ui.show_banner(&self.read());
            self.composer().recheck(self);
            self.show_problem();
        }
        self.refresh_toolbar();
        self.report_count();
    }

    /// Asks the user whether git may run on the server of the panel's remote workspace.
    pub(crate) fn ask_run_there(&self) {
        crate::host::host().ask_run_there(self.root());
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
        self.state().notice.show(problem);
        self.show_problem();
    }

    /// Shows the problem the state holds above the list, or hides it.
    pub(crate) fn show_problem(&self) {
        let problem = self.read().notice.shown().cloned();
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

/// Reads git for what changed on disk since the last read of `panel`, as its watch gathered it.
fn refresh_changed(panel: &GitPanel) {
    if panel.policy() == Policy::Untrusted && !crate::host::style().runs_untrusted {
        panel.watch().give_up();
        {
            let mut state = panel.state();
            state.phase = Phase::Untrusted;
            state.repo = None;
        }
        return panel.show_phase();
    }
    panel.watch().start(panel);
}
