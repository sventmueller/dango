//! What a tab tells the user beyond its own view: that it waits for an answer, that it finished while the user looked
//! elsewhere, and the running times it advances every second while it shows.

use std::cell::Cell;
use std::time::{Duration, SystemTime};

use ide_thread::Status;
use splat_i18n::tf;

use super::AgentKey;
use super::notify;
use super::tab::AgentTab;
use ide_ui_common::util::main_after;

/// How long a session stays idle before it counts as finished: Claude starts the next turn by itself once a subagent,
/// a background command or a stop hook hands it something, which leaves the session idle for a moment in between.
pub(crate) const FINISHED_SETTLE: Duration = Duration::from_secs(3);

/// How long a session stays idle before it counts as finished after subagents or background work ran in its work
/// cycle: the agent often takes up their results in a new turn some seconds later (E285).
pub(crate) const DELEGATED_SETTLE: Duration = Duration::from_secs(20);

/// A session's work cycle from the moment it got busy to a quiet that held, which decides when it finished (E285).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Cycle {
    /// Counts the times the session's work stopped or started, which tells a pending settle whether the session
    /// stayed quiet since.
    epoch: u64,
    /// Subagents or background work ran at some point of the cycle.
    delegated: bool,
}

impl Cycle {
    /// Takes in that the session was busy before and is now, with delegated work running now; the epoch and how long
    /// to wait when it just went quiet.
    pub(crate) fn moved(&mut self, busy_before: bool, busy_now: bool, delegating: bool) -> Option<(u64, Duration)> {
        self.delegated |= delegating;
        if busy_before == busy_now {
            return None;
        }
        self.epoch = self.epoch.wrapping_add(1);
        if busy_now {
            return None;
        }
        let settle = if self.delegated {
            DELEGATED_SETTLE
        } else {
            FINISHED_SETTLE
        };
        Some((self.epoch, settle))
    }

    /// Whether the settle of `epoch` confirms that the session finished, as it is `quiet` now; a confirmed finish
    /// ends the cycle.
    pub(crate) fn settled(&mut self, epoch: u64, quiet: bool) -> bool {
        if self.epoch != epoch || !quiet {
            return false;
        }
        self.delegated = false;
        true
    }
}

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
                notify::post(
                    &tab.controller,
                    &tab.tab_key(),
                    &title,
                    &tf("{} wartet auf deine Antwort.", &[tab.agent.name()]),
                );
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
            notify::post(
                &tab.controller,
                &tab.tab_key(),
                &tab.title(),
                &tf("{} ist fertig.", &[tab.agent.name()]),
            );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quiet_that_holds_is_one_finish() {
        let mut cycle = Cycle::default();
        assert_eq!(cycle.moved(false, true, false), None);
        let (epoch, wait) = cycle.moved(true, false, false).expect("quiet starts a settle");
        assert_eq!(wait, FINISHED_SETTLE);
        assert!(cycle.settled(epoch, true));
        assert!(!cycle.settled(epoch + 1, true), "no settle of its own");
    }

    #[test]
    fn work_that_starts_again_within_the_settle_is_no_finish() {
        let mut cycle = Cycle::default();
        cycle.moved(false, true, false);
        let (epoch, _) = cycle.moved(true, false, false).expect("settle");
        cycle.moved(false, true, false);
        assert!(!cycle.settled(epoch, true));
        let (later, _) = cycle.moved(true, false, false).expect("settle");
        assert!(!cycle.settled(later, false), "still busy as the settle ends");
    }

    #[test]
    fn delegated_work_anywhere_in_the_cycle_waits_longer_until_a_finish() {
        let mut cycle = Cycle::default();
        cycle.moved(false, true, false);
        cycle.moved(true, true, true);
        cycle.moved(true, true, false);
        let (epoch, wait) = cycle.moved(true, false, false).expect("settle");
        assert_eq!(wait, DELEGATED_SETTLE);
        cycle.moved(false, true, false);
        let (epoch_again, wait) = cycle.moved(true, false, false).expect("settle");
        assert_eq!(wait, DELEGATED_SETTLE, "the cycle goes on while no finish held");
        assert!(!cycle.settled(epoch, true));
        assert!(cycle.settled(epoch_again, true));
        cycle.moved(false, true, false);
        let (_, wait) = cycle.moved(true, false, false).expect("settle");
        assert_eq!(wait, FINISHED_SETTLE, "a finish ends the cycle");
    }
}
