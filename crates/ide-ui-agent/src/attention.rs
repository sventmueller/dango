//! What a tab tells the user beyond its own view: that it waits for an answer, that it finished while the user looked
//! elsewhere, and the running times it advances every second while it shows.

use std::cell::Cell;
use std::time::{Duration, SystemTime};

use ide_thread::Status;

use super::AgentKey;
use super::notify;
use super::tab::AgentTab;
use ide_ui_common::util::main_after;

use ide_agent_host::finish::Cycle;
#[cfg(feature = "selftest")]
pub(crate) use ide_agent_host::finish::FINISHED_SETTLE;
use ide_agent_host::notify::Notice;

/// Whether a turn ended while the user looked elsewhere, until the tab comes to the front, and the running times a
/// shown tab advances.
#[derive(Default)]
pub(crate) struct Attention {
    /// A turn ended while the user looked elsewhere.
    wanted: Cell<bool>,
    /// The work cycle that runs.
    cycle: Cell<Cycle>,
    /// How often the session finished, the decision the iPhone's notice follows (E285).
    finished: Cell<u64>,
    ticking: Cell<bool>,
}

impl Attention {
    /// Whether the tab wants the user's attention.
    pub(crate) fn wanted(&self) -> bool {
        self.wanted.get()
    }

    /// How often the session finished since the tab opened.
    pub(crate) fn finished(&self) -> u64 {
        self.finished.get()
    }

    /// The user saw the tab; whether it wanted their attention.
    pub(crate) fn seen(&self) -> bool {
        self.wanted.replace(false)
    }
}

impl Attention {
    pub(crate) fn status_moved(&self, tab: &AgentTab, before: Status, now: Status) {
        let title = tab.title();
        let elsewhere = notify::user_looks_elsewhere(tab.is_shown());
        match now {
            Status::Idle if before != Status::Idle => {
                if let Some(controller) = tab.controller() {
                    crate::host::host().turn_ended(controller.id(), &tab.cwd);
                }
                super::dialogs::goal_changed(tab);
                crate::checkpoint::turn_ended(tab);
                if tab.trust_note.restart_after_turn(tab) {
                    return;
                }
                tab.send_queued();
            }
            Status::RequiresAction if elsewhere => {
                let notice = Notice::waits(&tab.tab_key(), &title, tab.agent.name());
                notify::post(&tab.controller, &notice.key, &notice.title, &notice.body);
            }
            _ => {}
        }
        tab.refresh_tab_mark();
    }

    /// Counts a finish once the session's turn, compaction, every subagent and its background work have ended and
    /// it stayed so for the settle of its work cycle, and tells the user who looks elsewhere (E285). `delegating`
    /// says whether subagents or background work run now.
    pub(crate) fn work_moved(&self, tab: &AgentTab, busy_before: bool, busy_now: bool, delegating: bool) {
        let mut cycle = self.cycle.get();
        let settle = cycle.moved(busy_before, busy_now, delegating);
        self.cycle.set(cycle);
        let Some((epoch, wait)) = settle else { return };
        let bound = dispatch2::MainThreadBound::new(tab.me.borrow().clone(), tab.mtm);
        main_after(wait, move || {
            let Some(mtm) = objc2::MainThreadMarker::new() else {
                return;
            };
            if let Some(tab) = bound.into_inner(mtm).upgrade() {
                tab.attention.settled(&tab, epoch);
            }
        });
    }

    fn settled(&self, tab: &AgentTab, epoch: u64) {
        let quiet = {
            let state = tab.state.borrow();
            !state.busy() && !super::tab::delegates(state.thread())
        };
        let mut cycle = self.cycle.get();
        let finished = cycle.settled(epoch, quiet);
        self.cycle.set(cycle);
        if !finished {
            return;
        }
        self.finished.set(self.finished.get() + 1);
        if notify::user_looks_elsewhere(tab.is_shown()) {
            self.wanted.set(true);
            let notice = Notice::finished(&tab.tab_key(), &tab.title(), tab.agent.name());
            notify::post(&tab.controller, &notice.key, &notice.title, &notice.body);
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
        tick(tab.key);
    }
}

/// One second of running time for the tab `key`, again while anything runs and the tab shows. What its tab and the
/// workspace's row show follows the session's events, not this.
fn tick(key: AgentKey) {
    let Some(tab) = super::get(key) else { return };
    if !tab.is_shown() {
        tab.attention.ticking.set(false);
        return;
    }
    let live = tab.timeline.tick(SystemTime::now());
    let running = tab.status() != Status::Idle;
    if running
        && let Some(session) = tab.session()
        && let Some(state) = tab.agents()
    {
        super::usage::fetch(&state, &session, &tab.launcher.account());
    }
    if live || running {
        main_after(Duration::from_secs(1), move || tick(key));
    } else {
        tab.attention.ticking.set(false);
    }
}
