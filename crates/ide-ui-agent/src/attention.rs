//! What a tab tells the user beyond its own view: that it waits for an answer, that it finished while the user looked
//! elsewhere, and the running times it advances every second while it shows.

use crate::parts::attention::Attention;
use std::time::{Duration, SystemTime};

use ide_thread::Status;

use super::notify;
use super::tab::AgentTab;
use super::tab_ref::TabRef;
use ide_ui_common::util::main_after;

#[cfg(feature = "selftest")]
pub(crate) use ide_agent_host::finish::FINISHED_SETTLE;
use ide_agent_host::finish::asked_by_server;
use ide_agent_host::notify::Notice;

impl Attention {
    pub(crate) fn status_moved(&self, tab: &AgentTab, before: Status, now: Status) {
        let title = tab.title();
        let elsewhere = notify::user_looks_elsewhere(tab.is_shown());
        match now {
            Status::Idle if before != Status::Idle => {
                if let Some(controller) = tab.controller() {
                    crate::host::host().turn_ended(controller.id(), tab.cwd());
                }
                super::dialogs::goal_changed(tab);
                crate::checkpoint::turn_ended(tab);
                if tab.launcher.turn_ended(tab) {
                    return;
                }
                crate::sending::send_queued(tab);
            }
            Status::RequiresAction if elsewhere => {
                let notice = Notice::waits(&tab.tab_key(), &title, tab.identity.agent().name());
                notify::post(tab.place.workspace(), &notice.key, &notice.title, &notice.body);
            }
            _ => {}
        }
        tab.refresh_tab_mark();
    }

    /// Counts a finish once the session's turn, compaction, every subagent and its background work have ended and
    /// it stayed so for the settle of its work cycle, and tells the user who looks elsewhere. `delegating` says whether
    /// subagents or background work run now.
    pub(crate) fn work_moved(&self, tab: &AgentTab, busy_before: bool, busy_now: bool, delegating: bool) {
        let mut cycle = self.cycle.get();
        let settle = cycle.moved(busy_before, busy_now, delegating);
        self.cycle.set(cycle);
        let Some((epoch, wait)) = settle else { return };
        let settling = TabRef::of(tab);
        main_after(wait, move || {
            if let Some(tab) = settling.get() {
                tab.attention.settled(&tab, epoch);
            }
        });
    }

    fn settled(&self, tab: &AgentTab, epoch: u64) {
        let (quiet, told_elsewhere) = {
            let state = tab.state.borrow();
            let thread = state.thread();
            let quiet = !state.busy() && !super::tab::delegates(thread);
            (quiet, asked_by_server(thread))
        };
        let mut cycle = self.cycle.get();
        let finished = cycle.settled(epoch, quiet);
        self.cycle.set(cycle);
        if !finished || told_elsewhere {
            return;
        }
        self.finished.set(self.finished.get() + 1);
        if notify::user_looks_elsewhere(tab.is_shown()) {
            self.wanted.set(true);
            let notice = Notice::finished(&tab.tab_key(), &tab.title(), tab.identity.agent().name());
            notify::post(tab.place.workspace(), &notice.key, &notice.title, &notice.body);
        }
        // The tab's mark carries the finish to the companion's snapshot.
        tab.refresh_tab_mark();
    }

    /// Advances running times every second while anything runs and the tab shows; a tab in the background is caught
    /// up as it comes to the front.
    pub(crate) fn start_ticking(&self, tab: &AgentTab) {
        if !tab.is_shown() || self.ticking.replace(true) {
            return;
        }
        tick(&TabRef::of(tab));
    }
}

/// One second of running time for `tab`, again while anything runs and the tab shows. What its tab and the
/// workspace's row show follows the session's events, not this.
fn tick(tab: &TabRef) {
    let Some(tab) = tab.get() else { return };
    if !tab.is_shown() {
        tab.attention.ticking.set(false);
        return;
    }
    let live = tab.conversation().tick(SystemTime::now());
    let running = tab.status() != Status::Idle;
    if running
        && let Some(session) = tab.session()
        && let Some(state) = tab.agents()
    {
        crate::usage_asking::fetch(&state, &session, &tab.launcher.account(), tab.mtm);
    }
    if live || running {
        let tab = TabRef::of(&tab);
        main_after(Duration::from_secs(1), move || tick(&tab));
    } else {
        tab.attention.ticking.set(false);
    }
}
