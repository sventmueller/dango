//! The orders of a factory, what it remembers about each only while the app runs, and the entries of each step not
//! known to be on disk yet (E167): the one place an order changes, through [`Ledger::emit`].

use std::collections::BTreeMap;

use super::Cx;
use crate::effect::{Effect, Notice};
use crate::event::{Event, Phase};
use crate::evidence::Manifest;
use crate::ids::{OrderId, RunId};
use crate::input::InputKind;
use crate::log::LogFailure;
use crate::order::Order;
use crate::relevance::Change;
use crate::routing::Choice;
use crate::station::{Condition, FailReason, PauseReason, Station, WaitReason};
use crate::time::Millis;

/// What the factory remembers about an order only while the app runs: none of it is needed after a restart, where
/// every step it serves is done again.
#[derive(Debug, Clone, Default)]
pub(super) struct Scratch {
    /// The diff's paths and the head they belong to.
    pub(super) diff: Option<(String, Vec<Change>)>,
    /// The reviewer's input.
    pub(super) review_input: Option<(String, String)>,
    /// The manifest read last.
    pub(super) manifest: Option<Manifest>,
    /// The target was merged in during this take-over.
    pub(super) merged: bool,
    /// The head and base before the merge, for comparing the diffs (C56).
    pub(super) before_merge: Option<(String, String)>,
    /// The choice routing made for the session being started.
    pub(super) choice: Option<(Choice, bool)>,
    /// The session being started goes on with the role's earlier thread.
    pub(super) resuming: bool,
    /// The run whose result the order waits for; results of other runs are stale.
    pub(super) run: Option<RunId>,
    /// The station began and nothing of it has run yet.
    pub(super) fresh: bool,
    /// The next prompt hands the station over from another entry (E170).
    pub(super) handoff: bool,
    /// The current session's quota ran out; hand over at the turn's end.
    pub(super) switch: bool,
    /// When the running gate started, for the guard over its deadline.
    pub(super) gate_started: Option<Millis>,
    /// A stop of the running gate was asked for.
    pub(super) gate_stopping: bool,
    /// The gate command that runs, as it was when it started.
    pub(super) gate_running: Option<crate::workflow::GateCommand>,
    /// A result arrived while the order did not run, and its next step waits for it to run again.
    pub(super) held: bool,
}

/// An order and what the factory remembers about it, as they were before a step.
#[derive(Debug, Clone)]
pub(super) struct Kept {
    pub(super) seq: u64,
    pub(super) order: Order,
    pub(super) scratch: Scratch,
}

/// A factory's orders and what it keeps about them.
#[derive(Debug, Clone, Default)]
pub(super) struct Ledger {
    pub(super) orders: BTreeMap<OrderId, Order>,
    pub(super) scratch: BTreeMap<OrderId, Scratch>,
    /// Each order as it was before each step whose entries are not known to be on disk yet, by the first entry's
    /// place, to go back to when they cannot be written (E167).
    pub(super) unlogged: BTreeMap<OrderId, Vec<Kept>>,
    pub(super) runs: u64,
}

impl Ledger {
    pub(super) fn scratch(&mut self, id: &OrderId) -> &mut Scratch {
        self.scratch.entry(id.clone()).or_default()
    }

    /// Records `event` for order `id` and applies it.
    pub(super) fn emit(&mut self, cx: &mut Cx, id: &OrderId, event: Event) {
        let Some(order) = self.orders.get_mut(id) else { return };
        if cx.kept.insert(id.clone()) {
            let kept = Kept {
                seq: order.seq(),
                order: order.clone(),
                scratch: self.scratch.get(id).cloned().unwrap_or_default(),
            };
            self.unlogged.entry(id.clone()).or_default().push(kept);
        }
        let entry = order.record(cx.now, event);
        cx.step.log.push(entry);
    }

    /// A new run for order `id`, whose result is the only one the order takes from now on.
    pub(super) fn start_run(&mut self, id: &OrderId) -> RunId {
        self.runs += 1;
        let run = RunId(self.runs);
        self.scratch(id).run = Some(run);
        run
    }

    /// Whether `kind` is the result of a run the order no longer waits for.
    pub(super) fn stale(&self, kind: &InputKind) -> bool {
        let (id, run) = match kind {
            InputKind::Scanned(id, run, _) | InputKind::Diff(id, run, _) | InputKind::Compared(id, run, _) => (id, run),
            InputKind::GateDone { order, run_id, .. } => (order, run_id),
            _ => return false,
        };
        self.scratch.get(id).and_then(|s| s.run) != Some(*run)
    }

    pub(super) fn set_phase(&mut self, cx: &mut Cx, id: &OrderId, phase: Phase) {
        if self.orders.get(id).is_some_and(|o| *o.phase() != phase) {
            self.emit(cx, id, Event::Phase { phase });
        }
    }

    pub(super) fn set_condition(&mut self, cx: &mut Cx, id: &OrderId, condition: Condition) {
        if self.orders.get(id).is_some_and(|o| *o.condition() != condition) {
            self.emit(cx, id, Event::Condition { condition });
        }
    }

    pub(super) fn run(&mut self, cx: &mut Cx, id: &OrderId) {
        self.set_condition(cx, id, Condition::Running);
    }

    /// Lets order `id` wait for the user, with a notification unless the user works on it by hand.
    pub(super) fn wait(&mut self, cx: &mut Cx, id: &OrderId, reason: WaitReason) {
        let notice = match reason {
            WaitReason::ByHand => None,
            WaitReason::Acceptance => Some(Notice::ReadyForAcceptance),
            _ => Some(Notice::Waiting),
        };
        let condition = Condition::Waiting(reason);
        let new = self.orders.get(id).is_some_and(|o| *o.condition() != condition);
        self.set_phase(cx, id, Phase::Idle);
        self.set_condition(cx, id, condition);
        if let Some(notice) = notice.filter(|_| new) {
            cx.effect(Effect::Notify {
                order: id.clone(),
                notice,
            });
        }
    }

    pub(super) fn pause(&mut self, cx: &mut Cx, id: &OrderId, reason: PauseReason) {
        let budget = matches!(reason, PauseReason::Budget { .. });
        let condition = Condition::Paused(reason);
        let new = self.orders.get(id).is_some_and(|o| *o.condition() != condition);
        if budget && new {
            cx.effect(Effect::Notify {
                order: id.clone(),
                notice: Notice::BudgetSpent,
            });
        }
        self.set_condition(cx, id, condition);
    }

    pub(super) fn fail(&mut self, cx: &mut Cx, id: &OrderId, reason: FailReason) {
        self.stop_work(cx, id);
        self.set_phase(cx, id, Phase::Idle);
        self.set_condition(cx, id, Condition::Failed(reason));
        cx.effect(Effect::Notify {
            order: id.clone(),
            notice: Notice::Failed,
        });
    }

    /// Stops the running turn and gate of order `id`, if any.
    pub(super) fn stop_work(&mut self, cx: &mut Cx, id: &OrderId) {
        let Some(order) = self.orders.get(id) else { return };
        if let Some(turn) = order.crew().turn()
            && let Some(slot) = order.crew().session(turn.role())
        {
            cx.effect(Effect::StopTurn {
                order: id.clone(),
                session: slot.session().clone(),
            });
            let prompt = turn.prompt();
            self.emit(cx, id, Event::TurnStopped { prompt, why: None });
        }
        if matches!(self.orders.get(id).map(Order::phase), Some(Phase::Gate { .. })) {
            cx.effect(Effect::StopGate { order: id.clone() });
            self.scratch(id).run = None;
        }
    }

    /// Enters `station`; the next step comes from [`Factory::advance`].
    pub(super) fn enter(&mut self, cx: &mut Cx, id: &OrderId, station: Station) {
        self.emit(cx, id, Event::Entered { station });
        self.set_phase(cx, id, Phase::Idle);
        let scratch = self.scratch(id);
        scratch.fresh = true;
        scratch.diff = None;
        scratch.review_input = None;
        scratch.merged = false;
        scratch.manifest = None;
    }

    /// Orders that run, for parallelism and the wake lock: past intake, not finished, condition running, not held in a
    /// slot before the build (E174), and not split, as their parts do the work (E222).
    pub(super) fn running(&self) -> usize {
        self.orders
            .values()
            .filter(|o| o.station() != Station::Intake && !o.finished() && *o.condition() == Condition::Running)
            .filter(|o| !o.family().is_parent())
            .filter(|o| *o.phase() != Phase::Slot)
            .count()
    }

    /// Whether order `id` may start its next piece of work: only while it runs, or while an aborted one is cleaned up.
    /// A result that arrives otherwise is recorded, and the order holds in a phase from which resuming goes on.
    pub(super) fn moves(&mut self, id: &OrderId) -> bool {
        let moves = self
            .orders
            .get(id)
            .is_some_and(|o| matches!(o.condition(), Condition::Running | Condition::Aborted));
        self.scratch(id).held = !moves;
        moves
    }

    /// Takes the order back to what its log says, since its entries from `failure.seq` on are not on disk and none of
    /// their effects ran, and pauses it without an entry that could fail again; what earlier steps began goes on
    /// (E167).
    pub(super) fn log_failed(&mut self, failure: LogFailure) {
        let LogFailure { order: id, seq } = failure;
        let kept = self.unlogged.remove(&id).unwrap_or_default();
        if let Some(before) = kept.into_iter().find(|k| k.seq == seq) {
            self.orders.insert(id.clone(), before.order);
            self.scratch.insert(id.clone(), before.scratch);
        } else if seq == 0 {
            self.orders.remove(&id);
            self.scratch.remove(&id);
            return;
        }
        let Some(order) = self.orders.get_mut(&id) else { return };
        if !order.finished() {
            order.pause_unlogged(PauseReason::LogUnwritable);
        }
    }

    /// Pauses every order that runs, for `reason`.
    pub(super) fn pause_running(&mut self, cx: &mut Cx, reason: PauseReason) {
        let ids: Vec<OrderId> = self.orders.keys().cloned().collect();
        for id in ids {
            let running = self
                .orders
                .get(&id)
                .is_some_and(|o| !o.finished() && *o.condition() == Condition::Running);
            if running {
                self.pause(cx, &id, reason.clone());
            }
        }
    }
}
