//! How a tab takes in news of its session: the state decides what follows (`crate::news`), and the tab carries it out
//! on its parts, step by step.

use std::rc::Rc;
use std::sync::Arc;

use ide_thread::{Change, Thread};

use crate::news::{self, Reach, Step};
use crate::{AgentTab, State};

impl AgentTab {
    /// Shows the thread as `snapshot` has it and reacts to how its status moved.
    pub(crate) fn absorb(&self, snapshot: impl Into<Arc<Thread>>, changes: &[Change]) {
        let _interval = ide_core::signpost::begin(ide_core::signpost::name!("agent update"));
        let Some(cx) = self.agents() else { return };
        let thread: Arc<Thread> = snapshot.into();
        let acp = self.identity.agent().is_acp();
        // The steps call back into the tab, so the state is no longer borrowed once they run.
        let steps = news::take_in(&mut self.state.borrow_mut(), thread.clone(), changes, acp);
        let mut news = News {
            tab: self,
            cx: &cx,
            thread,
            changes,
            rows_appeared: false,
        };
        for step in steps {
            news.carry_out(step);
        }
    }
}

/// The news a tab carries out the steps of.
struct News<'a> {
    tab: &'a AgentTab,
    cx: &'a Rc<State>,
    thread: Arc<Thread>,
    changes: &'a [Change],
    /// Whether the timeline got its first row or lost its last one with the entries it shows now.
    rows_appeared: bool,
}

impl News<'_> {
    fn carry_out(&mut self, step: Step) {
        let tab = self.tab;
        match step {
            Step::StayAwake => tab.parking.seen(),
            Step::KeepConfirmed => crate::menus::keep_confirmed(tab),
            Step::ApplyPicks => crate::acp::acp_apply_choice(tab),
            Step::ShowEntries => self.show_entries(),
            Step::ShowState(reach) => self.show_state(reach),
            Step::ShowPlans => crate::plan::refresh_plan_docs(tab, self.cx),
            Step::ToolEnded => {
                if let Some(controller) = tab.controller() {
                    crate::host::host().tool_ended(controller.id(), tab.cwd());
                }
            }
            Step::AnswerPlanPlus => tab.plan_plus.moved(tab),
            Step::StatusMoved { before, now } => tab.attention.status_moved(tab, before, now),
            Step::ShowMark => tab.refresh_tab_mark(),
            Step::WorkMoved {
                before,
                now,
                delegating,
            } => tab.attention.work_moved(tab, before, now, delegating),
            Step::ShowQueue => tab.refresh_queue(),
            Step::SendQueued => crate::sending::send_queued(tab),
            Step::Persist => tab.persist(),
            Step::Tick => tab.attention.start_ticking(tab),
            Step::ShowWork { sessions } => self.show_work(sessions),
            Step::ThreadChanged => crate::host::host().thread_changed(tab),
        }
    }

    fn show_entries(&mut self) {
        let timeline = self.tab.conversation();
        let had_rows = timeline.count() > 0;
        timeline
            .inputs()
            .borrow_mut()
            .forget_answered(&self.thread, self.changes);
        timeline.apply(self.thread.clone(), self.changes);
        self.rows_appeared = had_rows != (timeline.count() > 0);
    }

    fn show_state(&self, reach: Reach) {
        let tab = self.tab;
        match reach {
            Reach::All => tab.refresh_in(self.cx),
            Reach::IfRowsAppeared { .. } if self.rows_appeared => tab.refresh_in(self.cx),
            Reach::IfRowsAppeared { status: true } => {
                let account = tab.launcher.account();
                let (usage, gauges) = (&self.cx.usage, &self.cx.context_gauges);
                tab.views
                    .status()
                    .show(usage, gauges, tab.state.borrow().thread(), &account);
            }
            Reach::IfRowsAppeared { status: false } => {}
        }
    }

    fn show_work(&self, sessions: bool) {
        let tab = self.tab;
        tab.refresh_work();
        if sessions && let Some(controller) = tab.controller() {
            crate::agent_panel::refresh(self.cx, &controller);
        }
        tab.activity_changed();
    }
}
