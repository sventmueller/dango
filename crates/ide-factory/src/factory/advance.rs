//! The next step of an order that runs and waits for nothing (E166): from its station and what its log says is done.
//! A station counts as done only when its gate passes; no agent can declare it done.

use super::ledger::{Ledger, Pace, Relay};
use super::{Cx, Factory};
use crate::choices::Flow;
use crate::criteria::Criterion;
use crate::effect::{AppEffect, CheckEffect, OperationEffect, SandboxRun, ScanRange};
use crate::event::{Action, Event, Phase, PromptKind, SkipWhy};
use crate::gates::scopes_overlap;
use crate::ids::{OperationId, OrderId};
use crate::order::{Ground, Order};
use crate::relevance::AGENT_CONFIG;
use crate::station::{Condition, FailReason, PauseReason, RiskClass, Role, Station, WaitReason};
use crate::workflow::rules::Rules;

impl Factory {
    /// Takes order `id` one step further, if it runs and waits for nothing.
    pub(super) fn advance(&mut self, cx: &mut Cx, id: &OrderId) {
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        let idle = matches!(
            order.phase(),
            Phase::Idle | Phase::Slot | Phase::Predecessors | Phase::Parts
        );
        if *order.condition() != Condition::Running || !idle || order.finished() {
            return;
        }
        let station = order.station();
        let fresh = self.ledger.scratch.get(id).is_some_and(|s| s.pace == Pace::Fresh);
        if fresh && station != Station::Intake && !self.regime.errors().is_empty() {
            self.ledger.pause(cx, id, PauseReason::InvalidWorkflow);
            return;
        }
        if fresh {
            self.ledger.scratch(id).pace = Pace::Underway;
        }
        match station {
            Station::Intake => self.intake(cx, id),
            Station::Spec => self.spec(cx, id),
            Station::Build => self.build(cx, id),
            Station::Review => self.review_next(cx, id),
            Station::Acceptance => self.acceptance(cx, id),
            Station::TakeOver => self.take_over_next(cx, id),
            Station::Done => {}
        }
    }

    /// Enters the build, or holds `id` in its slot while it may not build yet.
    fn enter_build(&mut self, cx: &mut Cx, id: &OrderId) {
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        if !self.ledger.build_free(order, self.regime.parallel_limit()) {
            self.ledger.set_phase(cx, id, Phase::Slot);
            return;
        }
        self.ledger.enter(cx, id, Station::Build);
        self.advance(cx, id);
    }

    fn intake(&mut self, cx: &mut Cx, id: &OrderId) {
        if !super::parts::predecessors_done(self, cx, id) {
            return;
        }
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        if !self.ledger.slot_free(self.regime.parallel_limit()) {
            self.ledger.set_phase(cx, id, Phase::Slot);
            return;
        }
        let released = order.options().flow == Flow::Single && order.issue_release().is_some();
        if let Some(origin) = order.options().issue.clone().filter(|_| !order.plans() && !released) {
            let markdown = crate::intake::spec_of(order.title(), order.goal(), order.criteria(), &origin);
            self.ledger.enter(cx, id, Station::Spec);
            self.ledger.emit(
                cx,
                id,
                Event::Specified {
                    markdown: markdown.clone(),
                    risk: None,
                },
            );
            cx.effect(AppEffect::WriteSpec {
                order: id.clone(),
                markdown,
            });
            self.advance(cx, id);
            return;
        }
        if !order.plans() && !order.options().rule_proposal {
            if !order.review().g1_skipped() && !order.review().approved() {
                self.ledger.emit(
                    cx,
                    id,
                    Event::Skipped {
                        station: Station::Spec,
                        why: if released {
                            SkipWhy::IssueReleased
                        } else {
                            SkipWhy::UserWroteSpec
                        },
                    },
                );
            }
            self.enter_build(cx, id);
        } else {
            self.ledger.enter(cx, id, Station::Spec);
            self.advance(cx, id);
        }
    }

    fn spec(&mut self, cx: &mut Cx, id: &OrderId) {
        if self
            .ledger
            .orders
            .get(id)
            .is_some_and(|o: &Order| o.family().is_parent())
        {
            super::parts::parts_next(self, cx, id);
            return;
        }
        if !self.ledger.ready(cx, self.regime.rules(), id) {
            return;
        }
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        let (rework, role) = (order.review().findings().is_some(), order.spec_role());
        if let Some(questions) = order.family().open_questions().filter(|_| !rework) {
            let questions = questions.to_vec();
            self.ledger.wait(cx, id, WaitReason::Clarification { questions });
            return;
        }
        if order.family().proposed_split().is_some() && !rework {
            self.ledger.wait(cx, id, WaitReason::SplitApproval);
            return;
        }
        if order.review().spec().is_some() && !rework {
            if order.review().approved() || order.review().g1_skipped() {
                self.ledger.end_session(cx, id, role);
                self.enter_build(cx, id);
            } else {
                self.ledger.wait(cx, id, WaitReason::SpecApproval);
            }
            return;
        }
        if let Some(session) = self.ensure_session(cx, id, role) {
            self.prompt(cx, id, role, &session, PromptKind::Plan);
        }
    }

    /// Takes the planner's answer as the specification; G1 follows unless the project and the order skip it.
    pub(super) fn specified(&mut self, cx: &mut Cx, id: &OrderId, answer: &str) {
        let spec = crate::spec::read_spec(answer);
        self.ledger.emit(
            cx,
            id,
            Event::Specified {
                markdown: answer.to_string(),
                risk: spec.risk,
            },
        );
        cx.effect(AppEffect::WriteSpec {
            order: id.clone(),
            markdown: answer.to_string(),
        });
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        let suggested = order.options().issue.is_some();
        if (order.criteria().is_empty() || suggested) && !spec.criteria.is_empty() {
            let criteria = crate::criteria::renumber(order.criteria(), spec.criteria);
            self.ledger.emit(cx, id, Event::CriteriaChanged { criteria });
        }
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        if order.options().scope.is_empty() && !spec.scope.is_empty() {
            let scope = spec
                .scope
                .iter()
                .map(|pattern| crate::gates::readable(pattern))
                .collect();
            let change = crate::options::OptionChange::Scope(scope);
            self.ledger.emit(cx, id, Event::OptionChanged { change });
        }
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        let skip = order.options().skip_spec_approval
            && order.options().issue.is_none()
            && !order.options().rule_proposal
            && self.regime.rules().skip_spec_approval()
            && order.expected_risk() == RiskClass::Low;
        self.ledger.set_phase(cx, id, Phase::Idle);
        if skip {
            self.ledger.emit(
                cx,
                id,
                Event::Skipped {
                    station: Station::Spec,
                    why: SkipWhy::SpecApprovalSkipped,
                },
            );
        }
        self.advance(cx, id);
    }

    fn build(&mut self, cx: &mut Cx, id: &OrderId) {
        if !self.ledger.ready(cx, self.regime.rules(), id) {
            return;
        }
        if !self.regime.rules().has_gates() {
            self.ledger.wait(cx, id, WaitReason::NoGatePlan);
            return;
        }
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        if order.crew().visit_turns() >= self.regime.rules().limits().turns_per_station() {
            self.ledger.fail(cx, id, FailReason::TurnsSpent);
            return;
        }
        let kind = if self.ledger.scratch.get(id).is_some_and(|s| s.relay == Relay::Due) {
            PromptKind::Handoff
        } else if order.review().findings().is_some() || order.review().comment().is_some() {
            PromptKind::Rework
        } else if order.provenance().iter().any(|p| p.role == Role::Builder) {
            PromptKind::Resume
        } else {
            PromptKind::Build
        };
        if let Some(session) = self.ensure_session(cx, id, Role::Builder) {
            self.prompt(cx, id, Role::Builder, &session, kind);
        }
    }

    fn acceptance(&mut self, cx: &mut Cx, id: &OrderId) {
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        let valid = order.review().evidence().is_some_and(|e| e.invalid().is_none());
        if !valid {
            self.ledger.enter(cx, id, Station::Review);
            self.advance(cx, id);
            return;
        }
        self.ledger.wait(cx, id, WaitReason::Acceptance);
    }

    /// After a successful turn of the builder: its word on the criteria where the turn asked for it, then its changes;
    /// an objection lets the order wait for the user instead.
    pub(super) fn built(&mut self, cx: &mut Cx, id: &OrderId, answer: Option<&str>) {
        if self.ledger.orders.get(id).is_some_and(Order::contract_due) {
            let reply = crate::contract::read_reply(answer);
            self.ledger
                .emit(cx, id, Event::CriteriaReplied { reply: reply.clone() });
            if let crate::contract::CriteriaReply::Objection(text) = reply {
                self.ledger.wait(cx, id, WaitReason::CriteriaObjection { text });
                return;
            }
        }
        self.ledger.after_turn(cx, id);
    }

    /// After the commit: the ref watch for turns of the builder, then on to the review.
    pub(super) fn after_commit(&mut self, cx: &mut Cx, id: &OrderId) {
        if !self.ledger.moves(id) {
            self.ledger.set_phase(cx, id, Phase::Refs);
            return;
        }
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        if order.station() == Station::Build {
            self.ledger.set_phase(cx, id, Phase::Refs);
            cx.effect(CheckEffect::CompareRefs { order: id.clone() });
        } else {
            self.leave_build(cx, id);
        }
    }

    /// The builder's work is committed: the evidence of the old state is void, and the review begins.
    pub(super) fn leave_build(&mut self, cx: &mut Cx, id: &OrderId) {
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        if order.review().evidence().is_some_and(|e| e.invalid().is_none()) {
            let why = if order.station() == Station::Acceptance {
                crate::evidence::Invalidation::PartialAcceptance
            } else {
                crate::evidence::Invalidation::Tree
            };
            self.ledger.emit(cx, id, Event::Invalidated { why });
        }
        self.ledger.end_session(cx, id, Role::Builder);
        self.ledger.enter(cx, id, Station::Review);
        self.advance(cx, id);
    }

    /// Picks up order `id` where it stopped, after a pause or a restart: what was in flight is asked for again, an
    /// operation whose result never came is verified first.
    pub(super) fn redo(&mut self, cx: &mut Cx, id: &OrderId) {
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        let phase = order.phase();
        let open = |op| order.work().open_ops().get(op).cloned();
        match phase {
            Phase::Preparing { op }
            | Phase::Committing { op }
            | Phase::Merging { op }
            | Phase::TakingOver { op }
            | Phase::Cleaning { op }
            | Phase::Publishing { op }
            | Phase::Verifying { op } => match open(&op) {
                Some(action) => {
                    let target = action.target(&op);
                    self.ledger.set_phase(cx, id, Phase::Verifying { op: op.clone() });
                    cx.effect(OperationEffect::Verify {
                        order: id.clone(),
                        op,
                        action,
                        target,
                    });
                }
                None => {
                    self.ledger.set_phase(cx, id, Phase::Idle);
                    self.advance(cx, id);
                }
            },
            Phase::TurnScan => self.ledger.after_turn(cx, id),
            Phase::Refs => self.after_commit(cx, id),
            Phase::Freezing
            | Phase::Starting { .. }
            | Phase::Turn { .. }
            | Phase::Retrying
            | Phase::Slot
            | Phase::Predecessors
            | Phase::Parts
            | Phase::Idle
            | Phase::Queue => {
                self.ledger.set_phase(cx, id, Phase::Idle);
                self.advance(cx, id);
            }
            Phase::Gate { .. } => {
                cx.effect(CheckEffect::StopGate { order: id.clone() });
                self.ledger.set_phase(cx, id, Phase::Idle);
                self.advance(cx, id);
            }
            Phase::Diffing
            | Phase::Scanning
            | Phase::ReviewInput
            | Phase::Manifest
            | Phase::Comparing
            | Phase::PublishScan => {
                self.ledger.set_phase(cx, id, Phase::Idle);
                self.advance(cx, id);
            }
            Phase::Rejecting => self.redo_rejecting(cx, id),
        }
    }

    /// Verifies a reversal of rejected hunks that began, since reversing them again would reverse others; reverses
    /// them when none began.
    fn redo_rejecting(&mut self, cx: &mut Cx, id: &OrderId) {
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        let begun = order
            .work()
            .open_ops()
            .iter()
            .find(|(_, action)| matches!(action, Action::RejectHunks { .. }))
            .map(|(op, action)| (op.clone(), action.clone()));
        match begun {
            Some((op, action)) => {
                let target = action.target(&op);
                self.ledger.set_phase(cx, id, Phase::Verifying { op: op.clone() });
                cx.effect(OperationEffect::Verify {
                    order: id.clone(),
                    op,
                    action,
                    target,
                });
            }
            None => {
                self.ledger.set_phase(cx, id, Phase::Idle);
                self.reject_hunks(cx, id);
            }
        }
    }
}

impl Ledger {
    /// Whether `order` may leave intake now: fewer orders run than may run at once.
    pub(super) fn slot_free(&self, parallel: u32) -> bool {
        self.running() < usize::try_from(parallel).unwrap_or(usize::MAX)
    }

    /// Whether `order` may begin to build now: as many orders as may run at once, and none of them in its path scope.
    /// Orders that build already count; `order` itself does not.
    pub(super) fn build_free(&self, order: &Order, parallel: u32) -> bool {
        let limit = usize::try_from(parallel).unwrap_or(usize::MAX);
        let building = self
            .orders
            .values()
            .filter(|o| {
                o.id() != order.id()
                    && o.station() >= Station::Build
                    && !o.finished()
                    && *o.condition() == Condition::Running
            })
            .count();
        building < limit && overlapping(self.orders.values(), order).is_none()
    }

    /// Whether the worktree and the frozen configuration are there; asks for what is missing. A setup command is part
    /// of the gate set, so it waits for the set's confirmation like the gates.
    pub(super) fn ready(&mut self, cx: &mut Cx, rules: &Rules, id: &OrderId) -> bool {
        let Some(order) = self.orders.get(id) else { return false };
        if order.work().worktree().is_none() && rules.setup().is_some() && !rules.gates_confirmed() {
            self.wait(cx, id, WaitReason::GateCommandsChanged);
            return false;
        }
        if order.work().worktree().is_none() {
            let (target, base) = match order.starting_point() {
                Ok(start) => start,
                Err(missing) => {
                    self.fail(cx, id, missing.reason());
                    return false;
                }
            };
            let action = Action::PrepareWorktree {
                branch: id.branch(),
                base: base.clone(),
                location: rules.location(),
            };
            let setup = rules.setup().map(|command| SandboxRun {
                command: command.to_string(),
                env: rules.gate_env().clone(),
                network: rules.network().to_vec(),
                sockets: rules.sockets().to_vec(),
                sandbox: rules.sandbox(),
                services: Vec::new(),
                deadline_ms: rules.limits().setup_ms(),
                output_limit: rules.limits().gate_output_bytes(),
            });
            if let Some(op) = self.begin(cx, id, action, |op| Phase::Preparing { op }) {
                cx.effect(OperationEffect::PrepareWorktree {
                    order: id.clone(),
                    op,
                    branch: id.branch(),
                    base,
                    target,
                    location: rules.location(),
                    copy: rules.copy().to_vec(),
                    setup,
                });
            }
            return false;
        }
        if order.work().frozen().is_none() {
            self.set_phase(cx, id, Phase::Freezing);
            cx.effect(CheckEffect::FreezeConfig {
                order: id.clone(),
                paths: AGENT_CONFIG.iter().map(|p| p.to_string()).collect(),
            });
            return false;
        }
        true
    }

    /// Records the start of `action` and enters the `phase` that waits for it; the operation's id, which its effect
    /// carries.
    pub(super) fn begin(
        &mut self,
        cx: &mut Cx,
        id: &OrderId,
        action: Action,
        phase: impl FnOnce(OperationId) -> Phase,
    ) -> Option<OperationId> {
        let op = self.orders.get(id)?.next_op();
        let (pre, target) = (action.pre(), action.target(&op));
        self.emit(
            cx,
            id,
            Event::Begun {
                op: op.clone(),
                action,
                pre,
                target,
            },
        );
        self.set_phase(cx, id, phase(op.clone()));
        Some(op)
    }

    /// After a successful turn of the builder, or the user's work by hand: scan the changes before committing them.
    pub(super) fn after_turn(&mut self, cx: &mut Cx, id: &OrderId) {
        self.set_phase(cx, id, Phase::TurnScan);
        if !self.moves(id) {
            return;
        }
        let Some(Ground {
            worktree, frozen, head, ..
        }) = self.ground(cx, id)
        else {
            return;
        };
        let run_id = self.start_run(id);
        cx.effect(CheckEffect::ScanSecrets {
            order: id.clone(),
            run_id,
            range: ScanRange::Pending { head },
            worktree,
            frozen,
        });
    }

    /// Commits the worktree's changes, the operation named in the commit's trailer.
    pub(super) fn commit(&mut self, cx: &mut Cx, id: &OrderId, message: String) {
        if !self.moves(id) {
            self.set_phase(cx, id, Phase::TurnScan);
            return;
        }
        let Some(Ground {
            worktree, head: parent, ..
        }) = self.ground(cx, id)
        else {
            return;
        };
        let action = Action::Commit {
            branch: id.branch(),
            parent: parent.clone(),
        };
        if let Some(op) = self.begin(cx, id, action, |op| Phase::Committing { op }) {
            cx.effect(OperationEffect::Commit {
                order: id.clone(),
                op,
                message,
                parent,
                worktree,
            });
        }
    }
}

/// The first other order of `orders` that `order` must not build beside: one that builds, is reviewed or is taken
/// over, in any condition, and whose path scope may touch the same files. Without a scope an order overlaps every
/// other. An order that waits for acceptance holds no scope: its diff is done, and the take-over queue checks again
/// against what was taken over before it.
pub(crate) fn overlapping<'a>(orders: impl IntoIterator<Item = &'a Order>, order: &Order) -> Option<&'a Order> {
    let scope = |o: &Order| (!o.options().scope.is_empty()).then(|| o.options().scope.clone());
    let mine = scope(order);
    orders.into_iter().find(|other| {
        other.id() != order.id()
            && matches!(other.station(), Station::Build | Station::Review | Station::TakeOver)
            && !other.finished()
            && scopes_overlap(mine.as_deref(), scope(other).as_deref())
    })
}

/// The criteria text for prompts.
pub(super) fn criteria_text(criteria: &[Criterion]) -> String {
    crate::prompt::criteria_list(criteria)
}
