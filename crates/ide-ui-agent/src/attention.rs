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

/// Whether a turn ended while the user looked elsewhere, until the tab comes to the front, and the running times a
/// shown tab advances.
#[derive(Default)]
pub(crate) struct Attention {
    /// A turn ended while the user looked elsewhere.
    wanted: Cell<bool>,
    /// Counts the times the session's work stopped or started, which tells a pending "finished" notification whether
    /// the session stayed quiet since.
    quiet_epoch: Cell<u64>,
    ticking: Cell<bool>,
}

impl Attention {
    /// Whether the tab wants the user's attention.
    pub(crate) fn wanted(&self) -> bool {
        self.wanted.get()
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

    /// Tells the user who looks elsewhere that the session finished, once its turn, every subagent and its background
    /// work have ended and it stayed so for `FINISHED_SETTLE`.
    pub(crate) fn work_moved(&self, tab: &AgentTab, busy_before: bool, busy_now: bool) {
        if busy_before == busy_now {
            return;
        }
        let epoch = self.quiet_epoch.get().wrapping_add(1);
        self.quiet_epoch.set(epoch);
        if busy_now {
            return;
        }
        let bound = dispatch2::MainThreadBound::new(tab.me.borrow().clone(), tab.mtm);
        main_after(FINISHED_SETTLE, move || {
            let Some(mtm) = objc2::MainThreadMarker::new() else {
                return;
            };
            let Some(tab) = bound.into_inner(mtm).upgrade() else {
                return;
            };
            let quiet =
                tab.state.borrow().status() == Status::Idle && !super::tab::delegates(tab.state.borrow().thread());
            if tab.attention.quiet_epoch.get() != epoch || !quiet || !notify::user_looks_elsewhere(tab.is_shown()) {
                return;
            }
            tab.attention.wanted.set(true);
            notify::post(
                &tab.controller,
                &tab.tab_key(),
                &tab.title(),
                &tf("{} ist fertig.", &[tab.agent.name()]),
            );
            tab.refresh_tab_mark();
        });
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
