//! Bringing what an agent tab and its window show up to date with the tab's state.

use std::rc::Rc;

use crate::source::Problem;
use crate::{Agent, AgentTab, State};

impl AgentTab {
    /// Shows the head, the timeline, the composer and the status line at the text size the user chose.
    pub(crate) fn text_size_changed(&self) {
        self.views.text_size_changed();
        #[cfg(feature = "checkpoints")]
        self.turn_bar.text_size_changed();
        self.refresh_chips();
        self.refresh_queue();
        if let Some(state) = self.agents() {
            crate::plan::text_size_changed(self, &state);
        }
        let blocked = self.state.borrow().problem().is_some();
        if blocked {
            self.refresh();
        }
    }

    /// Has the window read again what it shows of the session, its tab's title and mark, where that changed.
    pub(crate) fn activity_changed(&self) {
        let title = crate::format::first_line(&self.title(), 32);
        self.place.activity_changed(title, self.agent_status());
    }

    pub(crate) fn set_problem(&self, problem: Option<Problem>) {
        self.state.borrow_mut().set_problem(problem);
        self.refresh();
    }

    pub(crate) fn start_failed(&self, problem: Problem) {
        let replaced = self.state.borrow_mut().failed(problem);
        replaced.end();
        self.refresh();
    }

    /// Brings the head, the composer, the status line and the overlays up to date with the state.
    pub(crate) fn refresh(&self) {
        if let Some(cx) = self.agents() {
            self.refresh_in(&cx);
        }
    }

    /// `refresh` with the plan's usage and the context breakdown that `cx` keeps.
    pub(crate) fn refresh_in(&self, cx: &Rc<State>) {
        let (problem, thread, title) = {
            let state = self.state.borrow();
            (
                state.problem().cloned(),
                state.thread().clone(),
                state.title(&self.identity.untitled()),
            )
        };
        self.views.header().set_title(&title);
        self.views.header().set_bookmarked(self.state.borrow().bookmarked());
        self.refresh_remote();
        crate::handover::refresh(self);
        self.refresh_work();
        self.place.set_title(&crate::format::first_line(&title, 32));
        if matches!(self.identity.agent(), Agent::Claude)
            && let Some(session) = self.session()
        {
            crate::usage_asking::fetch(cx, &session, &self.launcher.account(), self.mtm);
        }
        self.show_status(cx, &thread);
        self.refresh_composer();
        let shown = problem.as_ref().map(|problem| {
            let methods = self.state.borrow().acp_caps().map(|caps| caps.auth_methods.clone());
            (problem, methods.unwrap_or_default())
        });
        self.views.show_problem(
            shown.as_ref().map(|(problem, methods)| (*problem, &methods[..])),
            self.identity.agent().name(),
            crate::tab_trust::wants_note(self, problem.as_ref()),
        );
        self.refresh_tab_mark();
    }

    /// Brings the status line up to date with the plan's usage.
    pub(crate) fn show_usage(&self, cx: &State) {
        let thread = self.state.borrow().thread().clone();
        self.show_status(cx, &thread);
    }

    fn show_status(&self, cx: &State, thread: &ide_thread::Thread) {
        self.views
            .status()
            .show(&cx.usage, &cx.context_gauges, thread, &self.launcher.account());
    }

    pub(crate) fn refresh_remote(&self) {
        use crate::header::{Reach, Remote};

        if let Some(session) = self.codex_remote.session(self) {
            self.views
                .header()
                .set_remote(&self.codex_remote.shown(&session), Reach::Codex);
            return;
        }
        let remote = self.session().map(|s| s.remote_control()).unwrap_or_default();
        self.views.header().set_remote(&Remote::of(&remote), Reach::Claude);
    }

    pub(crate) fn refresh_tab_mark(&self) {
        self.place.set_status(|| {
            if self.attention.wanted() && self.is_shown() && !crate::notify::user_looks_elsewhere(true) {
                self.attention.seen();
            }
            self.agent_status()
        });
    }

    /// Resumes presentation and live labels after a background tab comes back into view.
    pub(crate) fn show_pending(&self) {
        self.parking.seen();
        if self.attention.seen() {
            self.refresh_tab_mark();
        }
        self.conversation().show_pending();
        self.attention.start_ticking(self);
        self.parking.wake_deferred(self);
    }
}
