//! The CI panel's controller for what it shows: attaching it to a window, reading the service on the CI lane when the
//! user, a timer or a moved HEAD asks, handing the result to the model and bringing the views in line.

use std::rc::Rc;
use std::time::Duration;

use ide_ci::State as RunState;
use objc2::DefinedClass;

use super::load;
use super::model::{FIRST_WAIT, Phase, Refresh, Tab};
use super::panel::{CiPanel, with_panel};
use super::{model, work};
use ide_ci::panel::Loaded;
use ide_ui_common::panel::HeldReload;
use ide_ui_common::util::main_after;
use ide_ui_common::workbench::{Panel, Panels};
use ide_ui_common::workspace_host::{Trust, Workspace};

/// How long changes in `.git` gather before HEAD is read again.
const HEAD_DEBOUNCE: Duration = Duration::from_millis(1500);

impl CiPanel {
    /// Builds the panel for the window's folder `root`, puts it on the CI page and starts reading.
    pub(crate) fn attach(
        state: &Rc<crate::State>,
        window: Workspace,
        root: std::path::PathBuf,
        remote: Option<Rc<ide_ui_remote::Remote>>,
    ) {
        let root = root.canonicalize().unwrap_or(root);
        state.panels.detach(window);
        let panel = CiPanel::new(
            window.mtm(),
            state.panels.next_id(),
            Rc::downgrade(state),
            window.id(),
            root,
            remote,
        );
        window.set_panel_page(Panel::Ci, &panel.ui().page);
        let id = panel.id();
        HeldReload::watch(&panel.ui().page, move || {
            with_panel(id, CiPanel::came_into_view);
        });
        window.set_panel_accessory(Panel::Ci, &panel.ui().header);
        state.panels.insert(panel.id(), panel.clone());
        let host = crate::host::host();
        let idle = host.shown_panel(window.id()) != Some(Panel::Ci) && host.symbol_hidden(Panel::Ci);
        panel.ivars().idle.set(idle);
        panel.refresh(true);
    }

    /// The panel shows, or its symbol does again: it starts reading if it waited for that.
    pub(crate) fn wake(&self) {
        if self.ivars().idle.replace(false) {
            self.refresh(true);
        }
    }

    /// Reads the service again now, or right after the read that runs; `fresh` starts the wait for running runs over.
    pub(crate) fn refresh(&self, fresh: bool) {
        if self.ivars().idle.get() {
            return;
        }
        let trusted = self
            .workspace()
            .is_some_and(|w| w.is_trusted() || self.remote().is_some_and(|remote| remote.runs_there()));
        let refresh = self.state().refresh(trusted, fresh);
        let (known, tab) = match refresh {
            Refresh::Untrusted => return self.show(),
            Refresh::Queued => return,
            Refresh::Read { known, tab } => (known, tab),
        };
        let root = self.root().to_path_buf();
        let place = self.git_place();
        let id = self.id();
        let queued = work::run(
            move || load::load(&root, &place, known, tab),
            move |loaded| with_panel(id, |p| p.loaded(loaded)),
        );
        if !queued {
            self.state().refresh_not_started();
            self.plan(FIRST_WAIT);
        }
    }

    fn loaded(&self, loaded: Option<Loaded>) {
        let again = self.state().refresh_finished();
        let loaded = loaded.unwrap_or(Loaded::Failed(ide_ci::Error::Decode("panic".into()), None));
        let wait = self.state().apply(loaded, crate::model::problem);
        self.show();
        if let Some(state) = self.shared() {
            super::log_tab::refresh_for(&state, self.root(), &self.read().runs);
        }
        if again {
            self.refresh(false);
        } else if let Some(wait) = wait {
            self.plan(wait);
        }
    }

    /// Reads again after `wait`, unless another read was planned or started since.
    pub(crate) fn plan(&self, wait: Duration) {
        let planned = self.state().plan();
        let id = self.id();
        main_after(wait, move || {
            with_panel(id, |panel| {
                if panel.read().is_planned(planned) {
                    panel.refresh(false);
                }
            });
        });
    }

    /// Something in the folder changed; reads again when HEAD moved.
    pub(crate) fn changed(&self) {
        if !self.ivars().idle.get() && self.state().changed() {
            let id = self.id();
            main_after(HEAD_DEBOUNCE, move || with_panel(id, CiPanel::check_head));
        }
    }

    fn check_head(&self) {
        let root = self.root().to_path_buf();
        let place = self.git_place();
        let id = self.id();
        let queued = work::run(
            move || load::head_at(&root, &place).ok().map(|(_, head)| head),
            move |head| {
                with_panel(id, |panel| {
                    let moved = panel.state().head_read(head.flatten());
                    if moved {
                        panel.refresh(true);
                    }
                });
            },
        );
        if !queued {
            self.state().head_check_failed();
        }
    }

    /// Puts every view in line with the state and the activity bar's dot with the runs.
    pub(crate) fn show(&self) {
        let phase = self.read().phase.clone();
        self.ui().show_phase(self, &phase);
        if phase == Phase::Ready {
            self.ui().show_ready(self);
            if self.ivars().shown_revision.get() == Some(self.read().revision()) {
                self.ui().show_empty_list(self);
                self.retime_shown();
            } else {
                self.reload_outline();
            }
            self.start_clock();
        }
        self.ui().show_problem(self.read().problem.as_deref());
        let summary = RunState::summary(self.read().runs.iter().map(|r| r.run.state));
        if let Some(window) = self.workspace() {
            match summary.filter(|_| phase == Phase::Ready) {
                Some(state) => window.set_symbol_status(Panel::Ci, Some(model::word(state))),
                None => window.set_symbol_status(Panel::Ci, None),
            }
        }
    }

    pub(crate) fn set_problem(&self, problem: Option<String>) {
        self.state().set_problem(problem);
        self.ui().show_problem(self.read().problem.as_deref());
    }

    /// Shows `tab` and reads what it lists.
    pub(crate) fn choose_tab(&self, tab: Tab) {
        if self.state().choose_tab(tab) {
            self.show();
            self.refresh(true);
        }
    }
}

impl CiPanel {
    /// Where git runs for the panel's folder: on the server for a remote workspace's copy (E216), else here; taken on
    /// the main thread, as the workers know no remote workspace.
    fn git_place(&self) -> ide_git::Where {
        ide_ui_remote::git_place(self.root())
    }
}
