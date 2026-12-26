//! The orders of a factory, what it remembers about each only while the app runs, and the entries of each step not
//! known to be on disk yet (E167): the one place an order changes, through [`Ledger::emit`].

use std::collections::BTreeMap;

use super::{Cx, Refused};
use crate::effect::{AppEffect, CheckEffect, Notice, SessionEffect};
use crate::event::{Event, Phase};
use crate::evidence::Manifest;
use crate::fault::Fault;
use crate::ids::{CommitHash, OrderId, RequestId, ResumeId, RunId};
use crate::input::InputKind;
use crate::log::LogFailure;
use crate::order::{Ground, Order};
use crate::relevance::Change;
use crate::routing::Choice;
use crate::station::{Asked, Condition, FailReason, PauseReason, Station, WaitReason};
use crate::time::Millis;
use crate::workflow::GateCommand;

/// How far the target was merged in during this take-over.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) enum Merge {
    #[default]
    Due,
    /// The order's base and head before the merge, for comparing the diffs.
    Running {
        base: CommitHash,
        head: CommitHash,
    },
    Done,
}

/// Where routing got the entry of the session being started from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Origin {
    /// It goes on with the role's earlier thread, which this resumes.
    Resumed(ResumeId),
    /// The entry is new to the role; whether it is of a builder's vendor.
    Routed { same_vendor: bool },
}

#[derive(Debug, Clone)]
pub(super) struct Starting {
    pub(super) choice: Choice,
    pub(super) origin: Origin,
}

/// Whether the station passes to another entry.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Relay {
    #[default]
    None,
    /// The running session's quota ran out; another entry takes over at the turn's end.
    AtTurnEnd,
    /// The next prompt hands the station over.
    Due,
}

/// The gate command that runs, as it was when it started.
#[derive(Debug, Clone)]
pub(super) struct RunningGate {
    pub(super) command: GateCommand,
    /// For the guard over its deadline.
    pub(super) started: Millis,
    pub(super) stopping: bool,
}

/// How the order gets to its next step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Pace {
    #[default]
    Underway,
    /// The station began and nothing of it has run yet.
    Fresh,
    /// A result arrived while the order did not run, and its next step waits for it to run again.
    Held,
}

/// What the factory remembers about an order only while the app runs: none of it is needed after a restart, where
/// every step it serves is done again.
#[derive(Debug, Clone, Default)]
pub(super) struct Scratch {
    /// The diff's paths and the head they belong to.
    pub(super) diff: Option<(CommitHash, Vec<Change>)>,
    pub(super) review_input: Option<(String, String)>,
    /// The manifest read last.
    pub(super) manifest: Option<Manifest>,
    pub(super) merge: Merge,
    pub(super) starting: Option<Starting>,
    /// The run whose result the order waits for; results of other runs are stale.
    pub(super) run: Option<RunId>,
    pub(super) relay: Relay,
    pub(super) gate: Option<RunningGate>,
    pub(super) pace: Pace,
    /// What the running turn asked while an earlier request still waited for the user, oldest first.
    pub(super) requests: Vec<(RequestId, Asked)>,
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
    /// place, to go back to when they cannot be written.
    pub(super) unlogged: BTreeMap<OrderId, Vec<Kept>>,
    pub(super) runs: u64,
}

impl Ledger {
    pub(super) fn scratch(&mut self, id: &OrderId) -> &mut Scratch {
        self.scratch.entry(id.clone()).or_default()
    }

    /// Records `event` for order `id` and applies it.
    pub(super) fn emit(&mut self, cx: &mut Cx, id: &OrderId, event: Event) {
        let Some(order) = self.orders.get_mut(id).filter(|o| !o.newer()) else {
            return;
        };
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

    /// Whether `kind` is for an order whose log a newer build wrote in, for which nothing runs; a command of the user is
    /// refused.
    pub(super) fn only_shown(&self, cx: &mut Cx, kind: &InputKind) -> bool {
        let Some(id) = kind.order().filter(|id| self.orders.get(id).is_some_and(Order::newer)) else {
            return false;
        };
        if kind.commands() {
            cx.refuse(Some(id), Refused::NotNow);
        }
        true
    }

    /// Whether `kind` is the result of a run the order no longer waits for.
    pub(super) fn stale(&self, kind: &InputKind) -> bool {
        kind.run()
            .is_some_and(|(id, run)| self.scratch.get(id).and_then(|s| s.run) != Some(run))
    }

    pub(super) fn set_phase(&mut self, cx: &mut Cx, id: &OrderId, phase: Phase) {
        let Some(order) = self.orders.get(id) else { return };
        let phase = order.phase_here(phase);
        if order.phase() != phase {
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
            cx.effect(AppEffect::Notify {
                order: id.clone(),
                notice,
            });
        }
    }

    /// The turn of order `id` asks the user `request`, at once or after the request that waits already.
    pub(super) fn asked(&mut self, cx: &mut Cx, id: &OrderId, request: RequestId, asked: Asked) {
        let other = self.orders.get(id).is_some_and(|o| {
            matches!(o.condition(), Condition::Waiting(WaitReason::Question { request: open, .. }) if *open != request)
        });
        if other {
            let requests = &mut self.scratch(id).requests;
            if !requests.iter().any(|(open, _)| *open == request) {
                requests.push((request, asked));
            }
            return;
        }
        let event = Event::Asked {
            request: request.clone(),
        };
        self.emit(cx, id, event);
        self.wait(cx, id, WaitReason::Question { request, asked });
    }

    /// Asks the user the next open request of the running turn of order `id`, after one was answered; whether there was
    /// one.
    pub(super) fn asks_next(&mut self, cx: &mut Cx, id: &OrderId) -> bool {
        let turns = self.orders.get(id).is_some_and(|o| o.crew().turn().is_some());
        let requests = &mut self.scratch(id).requests;
        if !turns || requests.is_empty() {
            return false;
        }
        let (request, asked) = requests.remove(0);
        let event = Event::Asked {
            request: request.clone(),
        };
        self.emit(cx, id, event);
        self.wait(cx, id, WaitReason::Question { request, asked });
        true
    }

    pub(super) fn pause(&mut self, cx: &mut Cx, id: &OrderId, reason: PauseReason) {
        let budget = matches!(reason, PauseReason::Budget { .. });
        let condition = Condition::Paused(reason);
        let new = self.orders.get(id).is_some_and(|o| *o.condition() != condition);
        if budget && new {
            cx.effect(AppEffect::Notify {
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
        cx.effect(AppEffect::Notify {
            order: id.clone(),
            notice: Notice::Failed,
        });
    }

    /// Stops order `id` because its check `check` could not run, without a result of the check or a review round. An
    /// order that does not run keeps its phase, from which resuming asks for the check again.
    pub(super) fn not_run(&mut self, cx: &mut Cx, id: &OrderId, check: &str, fault: Fault) {
        if !self.moves(id) {
            return;
        }
        let effect = check.to_string();
        self.fail(cx, id, FailReason::Effect { effect, fault });
    }

    /// What the work of order `id` stands on; an order that lacks some of it stops with what is missing.
    pub(super) fn ground(&mut self, cx: &mut Cx, id: &OrderId) -> Option<Ground> {
        match self.orders.get(id)?.ground() {
            Ok(ground) => Some(ground),
            Err(missing) => {
                self.fail(cx, id, missing.reason());
                None
            }
        }
    }

    pub(super) fn stop_work(&mut self, cx: &mut Cx, id: &OrderId) {
        let Some(order) = self.orders.get(id) else { return };
        if let Some(turn) = order.crew().turn()
            && let Some(slot) = order.crew().session(turn.role())
        {
            cx.effect(SessionEffect::StopTurn {
                order: id.clone(),
                session: slot.session().clone(),
            });
            let prompt = turn.prompt();
            self.emit(cx, id, Event::TurnStopped { prompt, why: None });
        }
        if matches!(self.orders.get(id).map(Order::phase), Some(Phase::Gate { .. })) {
            cx.effect(CheckEffect::StopGate { order: id.clone() });
            self.scratch(id).run = None;
        }
    }

    /// Enters `station`; the next step comes from [`Factory::advance`].
    pub(super) fn enter(&mut self, cx: &mut Cx, id: &OrderId, station: Station) {
        let busy = self.orders.get(id).is_some_and(|o| o.phase() != Phase::Idle);
        self.emit(cx, id, Event::Entered { station });
        if busy {
            // Entering a station is idle already, but builds from before the phase belonged to it wait for the entry.
            self.emit(cx, id, Event::Phase { phase: Phase::Idle });
        }
        let scratch = self.scratch(id);
        scratch.pace = Pace::Fresh;
        scratch.diff = None;
        scratch.review_input = None;
        scratch.merge = Merge::Due;
        scratch.manifest = None;
    }

    /// Orders that run, for parallelism and the wake lock: past intake, not finished, condition running, not held in a
    /// slot before the build, and not split, as their parts do the work.
    pub(super) fn running(&self) -> usize {
        self.orders
            .values()
            .filter(|o| o.station() != Station::Intake && !o.finished() && *o.condition() == Condition::Running)
            .filter(|o| !o.family().is_parent())
            .filter(|o| o.phase() != Phase::Slot)
            .count()
    }

    /// Whether order `id` may start its next piece of work: only while it runs, or while an aborted one is cleaned up.
    /// A result that arrives otherwise is recorded, and the order holds in a phase from which resuming goes on.
    pub(super) fn moves(&mut self, id: &OrderId) -> bool {
        let moves = self
            .orders
            .get(id)
            .is_some_and(|o| matches!(o.condition(), Condition::Running | Condition::Aborted));
        let pace = &mut self.scratch(id).pace;
        if !moves {
            *pace = Pace::Held;
        } else if *pace == Pace::Held {
            *pace = Pace::Underway;
        }
        moves
    }

    /// Takes the order back to what its log says, since its entries from `failure.seq` on are not on disk and none of
    /// their effects ran, and pauses it without an entry that could fail again; what earlier steps began goes on.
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
