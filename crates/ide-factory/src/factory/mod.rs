//! The orchestrator of one project folder (E160, E166): all its orders, and [`Factory::handle`], which takes one
//! input and returns the step it leads to: log entries to append first, then effects to carry out (E167).

mod advance;
mod commands;
mod issue;
mod ledger;
mod parts;
mod plan;
mod publish;
mod restore;
mod review;
mod session;
mod supply;
mod takeover;

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

pub(crate) use advance::overlapping;
pub use parts::Families;
pub use restore::{RestoreProblem, Restored};
pub use supply::Supply;

use ledger::Ledger;

use crate::effect::Effect;
use crate::event::{Event, Phase};
use crate::ids::OrderId;
use crate::input::{Input, InputKind};
use crate::log::LogEntry;
use crate::options::{ChangeRefusal, SheetCheck};
use crate::order::Order;
use crate::station::{Condition, PauseReason, Stage, Station, WaitReason};
use crate::time::{Millis, Stamp};
use crate::workflow::WorkflowError;
use crate::workflow::rules::Rules;

/// What one input led to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Step {
    /// Entries to append to their order's log before any effect runs (E167).
    pub log: Vec<LogEntry>,
    /// What to do, in order.
    pub effects: Vec<Effect>,
    /// User commands that were refused, with why.
    pub refusals: Vec<Refusal>,
}

/// A refused user command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Refusal {
    /// The order it was for.
    pub order: Option<OrderId>,
    pub why: Refused,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "refused")]
pub enum Refused {
    UnknownOrder,
    /// An order of that id exists.
    Exists,
    /// The sheet does not let the order start.
    Sheet {
        /// What the sheet says.
        check: SheetCheck,
    },
    /// The command does not fit where the order stands.
    NotNow,
    /// G2 was given for evidence that is not the current, valid one.
    StaleEvidence,
    /// At class high, G2 needs the diff opened first (R70).
    OpenDiffFirst,
    Option {
        refusal: ChangeRefusal,
    },
    /// The confirmed hash is not the current gate command set's.
    StaleConfirmation,
    /// G1's edits leave a split that cannot stand (E222).
    Split {
        problem: crate::split::SplitProblem,
    },
}

/// All orders of one project folder.
#[derive(Debug, Clone)]
pub struct Factory {
    stage: Stage,
    rules: Rules,
    errors: Vec<WorkflowError>,
    supply: Supply,
    ledger: Ledger,
    power: Power,
    now: Stamp,
}

/// What the Mac's power and windows let the factory do, and whether it holds the wake lock.
#[derive(Debug, Clone)]
struct Power {
    asleep: Option<Millis>,
    woke: Option<Millis>,
    battery: bool,
    windows: bool,
    lock: bool,
}

/// The step being built while one input is handled.
pub(crate) struct Cx {
    now: Stamp,
    step: Step,
    /// The orders kept as they were before this step.
    kept: BTreeSet<OrderId>,
}

impl Cx {
    fn new(now: Stamp) -> Cx {
        Cx {
            now,
            step: Step::default(),
            kept: BTreeSet::new(),
        }
    }

    fn effect(&mut self, effect: Effect) {
        self.step.effects.push(effect);
    }

    fn refuse(&mut self, order: Option<&OrderId>, why: Refused) {
        self.step.refusals.push(Refusal {
            order: order.cloned(),
            why,
        });
    }
}

impl Factory {
    /// An empty factory for a folder, in `stage`, under `rules`.
    pub fn new(stage: Stage, rules: Rules) -> Factory {
        Factory {
            stage,
            errors: rules.errors().to_vec(),
            rules,
            supply: Supply::default(),
            ledger: Ledger::default(),
            power: Power {
                asleep: None,
                woke: None,
                battery: false,
                windows: true,
                lock: false,
            },
            now: Stamp::default(),
        }
    }

    /// The stage new orders run in; each order keeps the stage it was created in.
    pub fn stage(&self) -> Stage {
        self.stage
    }

    /// Lets new orders run in `stage`, such as once paths of two vendors are ready ([`crate::routing::stage_for`]).
    pub fn set_stage(&mut self, stage: Stage) {
        self.stage = stage;
    }

    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    /// The workflow file's errors; while there are any, no new station starts (E190).
    pub fn errors(&self) -> &[WorkflowError] {
        &self.errors
    }

    /// Every order, by id.
    pub fn orders(&self) -> impl Iterator<Item = &Order> {
        self.ledger.orders.values()
    }

    pub fn order(&self, id: &OrderId) -> Option<&Order> {
        self.ledger.orders.get(id)
    }

    /// The paths, quotas, daily account and figures it routes and budgets with.
    pub fn supply(&self) -> &Supply {
        &self.supply
    }

    /// The latest time an input carried.
    pub fn now(&self) -> Stamp {
        self.now
    }

    pub fn handle(&mut self, input: Input) -> Step {
        self.now = input.at;
        let mut cx = Cx::new(input.at);
        self.roll_day(&mut cx);
        self.dispatch(&mut cx, input.kind);
        self.release_queue(&mut cx);
        parts::release_parts(self, &mut cx);
        self.fill_slots(&mut cx);
        let running = self.ledger.running();
        self.power.update_lock(&mut cx, running, self.rules.awake_on_battery());
        cx.step
    }

    fn dispatch(&mut self, cx: &mut Cx, kind: InputKind) {
        match kind {
            InputKind::Rules(rules) => self.set_rules(cx, *rules),
            InputKind::Agents(agents) => {
                self.supply.agents = agents;
                let ids: Vec<OrderId> = self
                    .ledger
                    .orders
                    .values()
                    .filter(|o| {
                        matches!(
                            o.condition(),
                            Condition::Waiting(WaitReason::NoAgent | WaitReason::NoReviewer)
                        )
                    })
                    .filter(|o| self.supply.can_route(&Families::of(self), self.now.wall, o))
                    .map(|o| o.id().clone())
                    .collect();
                for id in ids {
                    self.ledger.run(cx, &id);
                    self.advance(cx, &id);
                }
            }
            InputKind::Quota(observation) => self.quota(cx, observation),
            InputKind::Day(day) => self.set_day(cx, day),
            InputKind::Metrics(metrics) => self.supply.metrics = *metrics,
            InputKind::Sleep => {
                self.power.asleep = Some(cx.now.mono);
                self.ledger.pause_running(cx, PauseReason::Sleep);
            }
            InputKind::Wake => self.wake(cx),
            InputKind::Battery(on) => self.power.battery = on,
            InputKind::Windows(open) => self.windows_changed(cx, open),
            InputKind::Quit => self.ledger.pause_running(cx, PauseReason::AppEnded),
            InputKind::Tick => self.tick(cx),
            InputKind::LogFailed(failure) => self.ledger.log_failed(failure),
            other if self.ledger.stale(&other) => {}
            other => self.command_or_result(cx, other),
        }
    }

    /// The app wrote the log of order `id` up to the entry before `next` (E167).
    pub fn logged(&mut self, id: &OrderId, next: u64) {
        if let Some(kept) = self.ledger.unlogged.get_mut(id) {
            kept.retain(|k| k.seq >= next);
            if kept.is_empty() {
                self.ledger.unlogged.remove(id);
            }
        }
    }

    /// How many orders may run at once: the rule set's number, one while the folder runs in stage 1 (E168).
    pub fn parallel_limit(&self) -> u32 {
        if self.stage == Stage::One {
            1
        } else {
            self.rules.limits().parallel_orders().max(1)
        }
    }

    /// Lets orders out of intake and into the build while slots are free and their path scopes allow (E168, E174),
    /// oldest first.
    fn fill_slots(&mut self, cx: &mut Cx) {
        let mut waiting: Vec<(Stamp, OrderId)> = self
            .ledger
            .orders
            .values()
            .filter(|o| o.station() == Station::Intake || *o.phase() == Phase::Slot)
            .filter(|o| *o.condition() == Condition::Running && !o.finished())
            .map(|o| (o.created(), o.id().clone()))
            .collect();
        waiting.sort_by_key(|(at, id)| (at.wall, at.mono, id.clone()));
        for (_, id) in waiting {
            self.advance(cx, &id);
        }
    }

    pub fn holds_wake_lock(&self) -> bool {
        self.power.lock
    }

    fn set_rules(&mut self, cx: &mut Cx, rules: Rules) {
        if !rules.errors().is_empty() {
            self.errors = rules.errors().to_vec();
            return;
        }
        let changed = rules.hash() != self.rules.hash();
        self.errors.clear();
        self.rules = rules;
        let ids: Vec<OrderId> = self.ledger.orders.keys().cloned().collect();
        for id in ids {
            let Some(order) = self.ledger.orders.get(&id) else {
                continue;
            };
            if order.finished() {
                continue;
            }
            match order.condition().clone() {
                Condition::Paused(PauseReason::InvalidWorkflow) => {
                    self.ledger.run(cx, &id);
                    self.advance(cx, &id);
                }
                Condition::Waiting(WaitReason::GateCommandsChanged | WaitReason::NoGatePlan) => {
                    self.ledger.run(cx, &id);
                    self.advance(cx, &id);
                }
                _ => {}
            }
            if changed {
                self.rules_changed(cx, &id);
            }
        }
    }

    /// Sends orders whose evidence the new rule set invalidates back to review (E163).
    fn rules_changed(&mut self, cx: &mut Cx, id: &OrderId) {
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        let holds = order.review().evidence().is_some_and(|e| e.invalid().is_none());
        let back = matches!(order.condition(), Condition::Waiting(WaitReason::Acceptance))
            || (order.station() == Station::TakeOver && *order.condition() == Condition::Running);
        if holds
            && matches!(order.station(), Station::Acceptance | Station::TakeOver)
            && !order.work().taken_over()
            && !order.work().branch_kept()
        {
            self.ledger.emit(
                cx,
                id,
                Event::Invalidated {
                    why: crate::evidence::Invalidation::Rules,
                },
            );
            if back {
                self.ledger.run(cx, id);
                self.ledger.enter(cx, id, Station::Review);
                self.advance(cx, id);
            }
        }
    }

    /// Lets orders waiting for one of `reasons` try again.
    fn retry_waiting(&mut self, cx: &mut Cx, reasons: impl Fn(&WaitReason) -> bool) {
        let ids: Vec<OrderId> = self
            .ledger
            .orders
            .values()
            .filter(|o| matches!(o.condition(), Condition::Waiting(r) if reasons(r)))
            .map(|o| o.id().clone())
            .collect();
        for id in ids {
            self.ledger.run(cx, &id);
            self.advance(cx, &id);
        }
    }

    fn windows_changed(&mut self, cx: &mut Cx, open: bool) {
        self.power.windows = open;
        let ids: Vec<OrderId> = self.ledger.orders.keys().cloned().collect();
        for id in ids {
            let Some(order) = self.ledger.orders.get(&id) else {
                continue;
            };
            match (open, order.condition()) {
                (false, Condition::Running) if !order.finished() => {
                    self.ledger.stop_work(cx, &id);
                    self.ledger.pause(cx, &id, PauseReason::NoWindow);
                }
                (true, Condition::Paused(PauseReason::NoWindow)) => self.resume(cx, &id),
                _ => {}
            }
        }
    }

    fn wake(&mut self, cx: &mut Cx) {
        let slept = self.power.asleep.take().map_or(0, |at| cx.now.mono.since(at));
        self.power.woke = Some(cx.now.mono);
        let ids: Vec<OrderId> = self.ledger.orders.keys().cloned().collect();
        for id in ids {
            let Some(order) = self.ledger.orders.get_mut(&id) else {
                continue;
            };
            if *order.condition() == Condition::Paused(PauseReason::Sleep) {
                order.shift(slept);
                self.ledger.run(cx, &id);
                let held = self.ledger.scratch.get(&id).is_some_and(|s| s.held);
                if held || self.ledger.orders.get(&id).is_some_and(|o| *o.phase() == Phase::Idle) {
                    self.redo(cx, &id);
                }
            }
        }
    }

    /// Resumes a paused order where it stopped.
    fn resume(&mut self, cx: &mut Cx, id: &OrderId) {
        self.ledger.run(cx, id);
        self.redo(cx, id);
    }
}

impl Power {
    /// Holds the wake lock while one of `running` orders runs, on battery only if the setting says so (E169).
    fn update_lock(&mut self, cx: &mut Cx, running: usize, awake_on_battery: bool) {
        let hold = running > 0 && self.asleep.is_none() && (!self.battery || awake_on_battery);
        if hold != self.lock {
            self.lock = hold;
            cx.effect(Effect::WakeLock { hold, running });
        }
    }

    /// Whether a failure now falls within the grace after waking, so it does not count (E168).
    fn in_wake_grace(&self, now: Millis, grace_ms: u64) -> bool {
        self.woke.is_some_and(|woke| now.since(woke) <= grace_ms)
    }
}
