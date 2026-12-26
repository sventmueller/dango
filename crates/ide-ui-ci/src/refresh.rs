//! The CI panel's controller for what it shows: attaching it to a window, reading the service on the CI lane when the
//! user, a timer or a moved HEAD asks, handing the result to the model and bringing the views in line.

use std::rc::Rc;
use std::time::Duration;

use objc2::DefinedClass;

use super::host::host;
use super::load;
use super::model::{FIRST_WAIT, Phase, Refresh, Tab};
use super::panel::{CiPanel, Source, State};
use super::{logs, model, work};
use ide_ci::panel::Loaded;
use ide_ui_common::panel::HeldReload;
use ide_ui_common::reading::{Ended, Ticket};
use ide_ui_common::util::main_after;
use ide_ui_common::workbench::{Panel, Panels};
use ide_ui_common::workspace_host::{Trust, Workspace};

/// How long changes in `.git` gather before HEAD is read again.
const HEAD_DEBOUNCE: Duration = Duration::from_millis(1500);

impl CiPanel {
    /// Builds the panel for the window's folder `root`, its links resolved, puts it on the CI page and starts reading.
    pub(crate) fn attach(
        state: &Rc<State>,
        window: Workspace,
        root: std::path::PathBuf,
        remote: Option<Rc<ide_ui_remote::Remote>>,
    ) {
        state.panels.detach(window);
        let panel = CiPanel::new(window.mtm(), state, window.id(), root, remote);
        window.set_panel_page(Panel::Ci, &panel.ui().page);
        let handle = panel.handle();
        HeldReload::watch(&panel.ui().page, move || handle.with(CiPanel::came_into_view));
        window.set_panel_accessory(Panel::Ci, &panel.ui().header);
        state.panels.insert(panel.handle().id(), panel.clone());
        let host = host();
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

    /// Runs `work` on the CI lane and hands its result to `then` with the panel, `None` if it panicked, unless the panel
    /// is gone by then; false when the lane is full.
    pub(crate) fn ask<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&CiPanel, Option<T>) + Send + 'static,
    ) -> bool {
        let handle = self.handle();
        work::run(work, move |result| handle.with(|panel| then(panel, result)))
    }

    /// Reads the service again now, or right after the read that runs; `fresh` starts the wait for running runs over.
    pub(crate) fn refresh(&self, fresh: bool) {
        if self.ivars().idle.get() {
            return;
        }
        let source = self.source();
        let refresh = self.state().refresh(source.allowed, fresh);
        self.ivars().reading.borrow_mut().point_at(source);
        let Refresh::Read { known, tab } = refresh else {
            return self.show();
        };
        let Some(ticket) = self.ivars().reading.borrow_mut().begin() else {
            return;
        };
        let root = self.root().to_path_buf();
        let place = self.git_place();
        let queued = self.ask(
            move || load::load(&root, &place, known, tab),
            move |panel, loaded| panel.loaded(&ticket, loaded),
        );
        if !queued {
            self.ivars().reading.borrow_mut().abandon();
            self.plan(FIRST_WAIT);
        }
    }

    /// The trust, the settings or the account changed: what a read under way finds is no answer any more, and the
    /// service is read anew.
    pub(crate) fn start_over(&self) {
        self.ivars().reading.borrow_mut().abandon();
        self.refresh(true);
    }

    /// What a read of the service that starts now is of.
    fn source(&self) -> Source {
        self.source_with(|w| w.is_trusted())
    }

    /// What the service is read of by now, for a read that ended: a change of trust abandons it by itself.
    fn source_shown(&self) -> Source {
        self.source_with(|w| w.shows_trusted())
    }

    fn source_with(&self, trusted: impl Fn(&Workspace) -> bool) -> Source {
        let remote = self.remote();
        Source {
            allowed: self
                .workspace()
                .is_some_and(|w| trusted(&w) || remote.is_some_and(|remote| remote.runs_there())),
            server: remote.map(|remote| remote.target().account()),
        }
    }

    fn loaded(&self, ticket: &Ticket<Source>, loaded: Option<Loaded>) {
        let ended = self.ivars().reading.borrow_mut().end_at(ticket, self.source_shown());
        let again = match ended {
            Ended::Current { again } => again,
            Ended::Stale => {
                if !self.ivars().reading.borrow().is_running() {
                    self.refresh(true);
                }
                return;
            }
        };
        let loaded = loaded.unwrap_or(Loaded::Failed(ide_ci::Error::Decode("panic".into()), None));
        let wait = self.state().apply(loaded, crate::model::problem);
        self.show();
        if let Some(app) = self.app() {
            logs::refresh_for(&app, self.root(), self.read().client.as_ref(), &self.read().runs);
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
        let handle = self.handle();
        main_after(wait, move || {
            handle.with(|panel| {
                if panel.read().is_planned(planned) {
                    panel.refresh(false);
                }
            });
        });
    }

    /// Something in the folder changed; reads again when HEAD moved.
    pub(crate) fn changed(&self) {
        if !self.ivars().idle.get() && self.state().changed() {
            let handle = self.handle();
            main_after(HEAD_DEBOUNCE, move || handle.with(CiPanel::check_head));
        }
    }

    fn check_head(&self) {
        let root = self.root().to_path_buf();
        let place = self.git_place();
        let queued = self.ask(
            move || load::head_at(&root, &place).map(|(_, head)| head).map_err(|_| ()),
            |panel, head| {
                // A HEAD that could not be read may have moved; the read that follows shows why.
                let failed = matches!(head, Some(Err(())));
                let moved = panel.state().head_read(head.and_then(Result::ok));
                if moved || failed {
                    panel.refresh(true);
                }
            },
        );
        if !queued {
            self.state().head_check_failed();
        }
    }

    /// Puts every view in line with the state and the activity bar symbol's status word with the runs.
    pub(crate) fn show(&self) {
        let phase = self.read().phase.clone();
        let problem = self.read().problem.clone();
        self.ui()
            .show_phase(self, &phase, self.sign_in_waiting().code(), problem.as_deref());
        if phase == Phase::Ready {
            self.ui().show_tab(&self.read());
            self.show_list();
        }
        self.ui().show_problem(self.read().problem.as_deref());
        let summary = ide_ci::Run::current_state(self.read().runs.iter().map(|r| &r.run));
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
    /// Where git runs for the panel's folder: on the server for a remote workspace's copy, else here; taken on the main
    /// thread, as the workers know no remote workspace.
    fn git_place(&self) -> ide_git::Where {
        ide_ui_remote::git_place(self.root())
    }
}

#[cfg(test)]
mod tests {
    use ide_ui_common::reading::Reading;

    use super::*;

    #[test]
    fn what_was_read_before_the_trust_or_the_server_changed_is_dropped() {
        let here = || Source {
            allowed: true,
            server: None,
        };
        let there = |server: &str| Source {
            allowed: true,
            server: Some(server.into()),
        };
        for (before, now) in [(here(), Source::default()), (there("dev@a"), there("dev@b"))] {
            let mut reading = Reading::new(before.clone());
            let ticket = reading.begin().unwrap();
            assert_eq!(reading.end_at(&ticket, now), Ended::Stale);
            reading.point_at(before.clone());
            let ticket = reading.begin().unwrap();
            assert_eq!(reading.end_at(&ticket, before), Ended::Current { again: false });
        }
    }
}
