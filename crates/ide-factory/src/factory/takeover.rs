//! The take-over (E164, F49, C56): one order at a time per target branch (E174), the target merged into the order's
//! branch first, the evidence checked against the new base and manifest, then the take-over and the clean-up of
//! checkpoints before the worktree (C70). Also the results of every operation and their verification after a restart
//! (E167).

use super::ledger::{Ledger, Merge};
use super::{Cx, Factory};
use crate::effect::{AppEffect, CheckEffect, Notice, OperationEffect};
use crate::event::{Action, Event, OpResult, Phase};
use crate::evidence::Invalidation;
use crate::fault::{Fault, FaultKind, UNEXPECTED_RESULT};
use crate::gates::CommandOutcome;
use crate::ids::{BranchName, CommitHash, OperationId, OrderId, WorktreePath};
use crate::order::{Ground, Order};
use crate::station::{Condition, FailReason, Station, WaitReason};

impl Factory {
    /// Lets every queued order go on whose queue has no order ahead of it any more, oldest first: the head may have
    /// left by any way, done, aborted, paused, waiting or back in the review. Runs after every input.
    pub(super) fn release_queue(&mut self, cx: &mut Cx) {
        let mut queued: Vec<(crate::time::Stamp, OrderId)> = self
            .ledger
            .orders
            .values()
            .filter(|o| o.phase() == Phase::Queue && *o.condition() == Condition::Running)
            .filter_map(|o| entered_take_over(o).map(|at| (at, o.id().clone())))
            .collect();
        queued.sort_by_key(|(at, id)| (at.wall, at.mono, id.clone()));
        for (_, id) in queued {
            let free = self
                .ledger
                .orders
                .get(&id)
                .is_some_and(|o| o.phase() == Phase::Queue && !self.ledger.queued_behind(o));
            if free {
                self.ledger.set_phase(cx, &id, Phase::Idle);
                self.advance(cx, &id);
            }
        }
    }

    pub(super) fn take_over_next(&mut self, cx: &mut Cx, id: &OrderId) {
        if !self.ledger.moves(id) {
            self.ledger.set_phase(cx, id, Phase::Idle);
            return;
        }
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        if order.work().taken_over() || order.work().branch_kept() {
            self.cleanup_next(cx, id, false);
            return;
        }
        if self.ledger.queued_behind(order) {
            self.ledger.set_phase(cx, id, Phase::Queue);
            return;
        }
        let Some(ground) = self.ledger.ground(cx, id) else {
            return;
        };
        let scratch = self.ledger.scratch.get(id).cloned().unwrap_or_default();
        if scratch.merge != Merge::Done {
            let Ground { target, base, head, .. } = ground;
            self.ledger.scratch(id).merge = Merge::Running {
                base,
                head: head.clone(),
            };
            self.ledger.merge_target(cx, id, head, target);
            return;
        }
        let Some(manifest) = scratch.manifest else {
            self.ledger.read_manifest(cx, self.regime.rules(), id);
            return;
        };
        let now = super::review::bound(self.regime.rules(), &ground, manifest);
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        let valid = order
            .review()
            .evidence()
            .is_some_and(|e| e.valid_for(&now) && order.acceptance().accepted() == Some(e.fingerprint()));
        if !valid {
            let why = order
                .review()
                .evidence()
                .and_then(|e| e.bound().changed(&now))
                .unwrap_or(Invalidation::Manifest);
            self.ledger.emit(cx, id, Event::Invalidated { why });
            self.ledger.enter(cx, id, Station::Review);
            self.advance(cx, id);
            return;
        }
        let Ground {
            target,
            base: expected,
            head,
            ..
        } = ground;
        let action = Action::TakeOver {
            target: target.clone(),
            head: head.clone(),
            expected: expected.clone(),
        };
        if let Some(op) = self.ledger.begin(cx, id, action, |op| Phase::TakingOver { op }) {
            cx.effect(OperationEffect::TakeOver {
                order: id.clone(),
                op,
                target,
                head,
                expected,
            });
        }
    }

    /// Removes checkpoints, then the worktree, also one a stopped preparation left behind, and the branch unless
    /// `keep_branch` or the user kept it; after a take-over or with the branch kept the order is done, after an abort it
    /// stays aborted.
    pub(super) fn cleanup_next(&mut self, cx: &mut Cx, id: &OrderId, keep_branch: bool) {
        if !self.ledger.moves(id) {
            self.ledger.set_phase(cx, id, Phase::Idle);
            return;
        }
        for role in crate::station::Role::ALL {
            self.ledger.end_session(cx, id, role);
        }
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        let preparing = |a: &Action| matches!(a, Action::PrepareWorktree { .. });
        if !order.work().checkpoints_removed() {
            let threads = order.checkpoint_threads();
            let action = Action::RemoveCheckpoints {
                threads: threads.clone(),
            };
            if let Some(op) = self.ledger.begin(cx, id, action, |op| Phase::Cleaning { op }) {
                cx.effect(OperationEffect::RemoveCheckpoints {
                    order: id.clone(),
                    op,
                    threads,
                });
            }
            return;
        }
        // Its worktree goes once the preparation ended, which leads here again.
        if order.work().open_ops().values().any(preparing) {
            self.ledger.set_phase(cx, id, Phase::Idle);
            return;
        }
        // Without a path the app finds the worktree by the order.
        let unfinished = order.work().unfinished_worktree().then(|| WorktreePath::new(""));
        if let Some(path) = order.work().worktree().cloned().or(unfinished) {
            let keep_branch = keep_branch || order.work().branch_kept();
            let accepted =
                order.condition() != &Condition::Aborted && (order.work().taken_over() || order.work().branch_kept());
            let reports = if accepted {
                crate::reports::named(&order.options().scope)
            } else {
                Vec::new()
            };
            let action = Action::RemoveWorktree {
                path: path.clone(),
                branch: id.branch(),
            };
            if let Some(op) = self.ledger.begin(cx, id, action, |op| Phase::Cleaning { op }) {
                cx.effect(OperationEffect::RemoveWorktree {
                    order: id.clone(),
                    op,
                    path,
                    branch: id.branch(),
                    keep_branch,
                    reports,
                });
            }
            return;
        }
        let finishes = order.condition() != &Condition::Aborted && order.station() == Station::TakeOver;
        let split =
            order.family().is_parent() && order.condition() != &Condition::Aborted && order.station() == Station::Spec;
        self.ledger.set_phase(cx, id, Phase::Idle);
        if split {
            super::parts::parts_next(self, cx, id);
        } else if finishes {
            self.ledger.enter(cx, id, Station::Done);
            cx.effect(AppEffect::Notify {
                order: id.clone(),
                notice: Notice::Done,
            });
            self.ledger.publish_when_done(cx, id);
        }
    }

    /// An operation finished. Its result leads on only while the order still waits for it; one that comes after a
    /// command of the user moved the order elsewhere is recorded and goes no further.
    pub(super) fn done(&mut self, cx: &mut Cx, id: &OrderId, op: OperationId, result: OpResult) {
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        let Some(action) = order.work().open_ops().get(&op).cloned() else {
            return;
        };
        let awaited = phase_op(&order.phase()) == Some(&op)
            || matches!((order.phase(), &action), (Phase::Rejecting, Action::RejectHunks { .. }));
        self.ledger.emit(
            cx,
            id,
            Event::Finished {
                op,
                result: result.clone(),
            },
        );
        if self.after_abort(cx, id, awaited, &action, &result) || !awaited {
            return;
        }
        if let Some(step) = action.publish_step() {
            self.ledger.published_step(cx, id, step, result);
            return;
        }
        if let OpResult::Failed { fault } = &result {
            let effect = action_name(&action).to_string();
            let fault = fault.clone();
            self.ledger.fail(cx, id, FailReason::Effect { effect, fault });
            return;
        }
        self.ledger.set_phase(cx, id, Phase::Idle);
        match (&action, result) {
            (Action::PrepareWorktree { .. }, OpResult::Prepared { setup, .. }) => {
                if self.ledger.prepared(cx, id, setup.as_ref()) {
                    self.advance(cx, id);
                }
            }
            (Action::Commit { .. }, OpResult::Committed { .. } | OpResult::NothingToCommit) => {
                self.after_commit(cx, id)
            }
            (Action::RejectHunks { .. }, OpResult::Reversed) => {
                self.ledger
                    .commit(cx, id, "Leave out the hunks rejected at acceptance".into());
            }
            (Action::MergeTarget { .. }, OpResult::Merged { head, base, moved, .. }) => {
                self.merged(cx, id, head, base, moved);
            }
            (Action::MergeTarget { .. }, OpResult::Conflict { paths }) => {
                if self.ledger.orders.get(id).map(Order::station) == Some(Station::Review) {
                    self.rework(cx, id, &conflict_text(&paths));
                } else {
                    self.ledger.conflicted(cx, id, &paths);
                    self.advance(cx, id);
                }
            }
            (Action::TakeOver { .. }, OpResult::TakenOver { .. }) => self.cleanup_next(cx, id, false),
            (Action::TakeOver { .. }, OpResult::Blocked { blocker }) => {
                self.ledger.wait(cx, id, WaitReason::TakeOverBlocked { blocker });
            }
            (Action::TakeOver { .. }, OpResult::TargetMoved) => {
                self.ledger.scratch(id).merge = Merge::Due;
                self.ledger.scratch(id).manifest = None;
                self.take_over_next(cx, id);
            }
            (Action::RemoveCheckpoints { .. } | Action::RemoveWorktree { .. }, OpResult::Removed) => {
                self.cleanup_next(cx, id, false);
            }
            // Going on as if the action were done would ask for it again without end.
            (action, other) => {
                let effect = action_name(action).to_string();
                let fault = Fault::new(
                    FaultKind::Permanent,
                    UNEXPECTED_RESULT,
                    format!("unexpected result: {other:?}"),
                );
                self.ledger.fail(cx, id, FailReason::Effect { effect, fault });
            }
        }
    }

    /// Takes the end of `action` for order `id` if it was aborted: a cleanup that failed waits for the user to try it
    /// again, and anything begun before the abort leads only to the cleanup. Whether the order was aborted.
    fn after_abort(&mut self, cx: &mut Cx, id: &OrderId, awaited: bool, action: &Action, result: &OpResult) -> bool {
        let Some(order) = self.ledger.orders.get(id) else {
            return false;
        };
        if *order.condition() != Condition::Aborted {
            return false;
        }
        if awaited && action.cleans() && matches!(result, OpResult::Failed { .. }) {
            self.ledger.set_phase(cx, id, Phase::Idle);
            cx.effect(AppEffect::Notify {
                order: id.clone(),
                notice: Notice::Failed,
            });
        } else if awaited || (order.phase() == Phase::Idle && !action.cleans()) {
            self.cleanup_next(cx, id, false);
        }
        true
    }

    /// The target branch was merged in: an unmoved target goes on, a moved one sends the order back to the review, where
    /// G2 stands only for a byte-identical diff. In the review, after a conflict, the row begins on the new base.
    fn merged(&mut self, cx: &mut Cx, id: &OrderId, new_head: CommitHash, new_base: CommitHash, moved: bool) {
        if let Some(order) = self.ledger.orders.get(id).filter(|o| o.station() == Station::Review) {
            if !order.review().gates().is_empty() {
                self.ledger.enter(cx, id, Station::Review);
            }
            return self.advance(cx, id);
        }
        if !moved {
            self.ledger.scratch(id).merge = Merge::Done;
            return self.take_over_next(cx, id);
        }
        let before = std::mem::take(&mut self.ledger.scratch(id).merge);
        let Merge::Running {
            base: old_base,
            head: old_head,
        } = before
        else {
            return self.base_moved(cx, id);
        };
        if !self.ledger.moves(id) {
            return self.base_moved(cx, id);
        }
        self.ledger.set_phase(cx, id, Phase::Comparing);
        let run_id = self.ledger.start_run(id);
        cx.effect(CheckEffect::CompareDiffs {
            order: id.clone(),
            run_id,
            old_base,
            old_head,
            new_base,
            new_head,
        });
    }

    /// Whether the diff against the new base is byte for byte the old: then G2 stands, and either way gates and
    /// reviewer run again.
    pub(super) fn compared(&mut self, cx: &mut Cx, id: &OrderId, identical: bool) {
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        if order.phase() != Phase::Comparing {
            return;
        }
        if identical && order.acceptance().accepted().is_some() {
            self.ledger.emit(cx, id, Event::AcceptanceKept);
        }
        self.base_moved(cx, id);
    }

    /// The order rests on another base now: its evidence is void, and the review begins again.
    fn base_moved(&mut self, cx: &mut Cx, id: &OrderId) {
        let why = Invalidation::Base;
        self.ledger.emit(cx, id, Event::Invalidated { why });
        self.ledger.enter(cx, id, Station::Review);
        self.advance(cx, id);
    }

    /// Reverses the hunks the user rejected at G2, as an operation a restart verifies: done twice, it would reverse
    /// hunks the first run left in place.
    pub(super) fn reject_hunks(&mut self, cx: &mut Cx, id: &OrderId) {
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        let Some(hunks) = rejected_hunks(order) else {
            self.ledger.set_phase(cx, id, Phase::Idle);
            self.advance(cx, id);
            return;
        };
        let Some(ground) = self.ledger.ground(cx, id) else {
            return;
        };
        let action = Action::RejectHunks {
            head: ground.head,
            hunks: hunks.clone(),
        };
        if let Some(op) = self.ledger.begin(cx, id, action, |_| Phase::Rejecting) {
            cx.effect(OperationEffect::RejectHunks {
                order: id.clone(),
                op,
                hunks,
                base: ground.base,
                worktree: ground.worktree,
            });
        }
    }

    /// After a restart: an operation's target state holds (it happened) or not (it is done again).
    pub(super) fn verified(&mut self, cx: &mut Cx, id: &OrderId, op: OperationId, reached: Option<OpResult>) {
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        let Some(action) = order.work().open_ops().get(&op).cloned() else {
            return;
        };
        if action.publish_step().is_some() {
            self.ledger.publish_verified(cx, id, op, reached);
            return;
        }
        let running = *order.condition() == Condition::Running || *order.condition() == Condition::Aborted;
        let awaited = phase_op(&order.phase()) == Some(&op)
            || matches!((order.phase(), &action), (Phase::Rejecting, Action::RejectHunks { .. }));
        match reached {
            // An operation the order moved on from, such as a preparation stopped by an abort, only closes.
            None if !awaited => {
                self.ledger.emit(cx, id, Event::Dropped { op });
                if self.ledger.orders.get(id).is_some_and(Order::cleanup_due) {
                    self.cleanup_next(cx, id, false);
                }
            }
            Some(result) if running => self.done(cx, id, op, result),
            // Left open, so resuming verifies it again and goes on to commit the reversal.
            Some(_) if matches!(action, Action::RejectHunks { .. }) => {}
            Some(result) => {
                self.ledger.emit(cx, id, Event::Finished { op, result });
                let next = if matches!(action, Action::Commit { .. }) {
                    Phase::Refs
                } else {
                    Phase::Idle
                };
                self.ledger.set_phase(cx, id, next);
            }
            None => {
                self.ledger.emit(cx, id, Event::Dropped { op });
                self.ledger.set_phase(cx, id, redo_phase(&action));
                if self
                    .ledger
                    .orders
                    .get(id)
                    .is_some_and(|o| *o.condition() == Condition::Aborted)
                {
                    self.cleanup_next(cx, id, false);
                } else if running {
                    self.redo(cx, id);
                }
            }
        }
    }
}

impl Ledger {
    /// Merges `target` into the branch of order `id`, whose head is `head`.
    pub(super) fn merge_target(&mut self, cx: &mut Cx, id: &OrderId, head: CommitHash, target: BranchName) {
        let action = Action::MergeTarget {
            branch: id.branch(),
            head,
            target: target.clone(),
        };
        if let Some(op) = self.begin(cx, id, action, |op| Phase::Merging { op }) {
            cx.effect(OperationEffect::MergeTarget {
                order: id.clone(),
                op,
                target,
            });
        }
    }

    /// The worktree is there; a setup command that failed stops the order. Whether the order goes on.
    fn prepared(&mut self, cx: &mut Cx, id: &OrderId, setup: Option<&CommandOutcome>) -> bool {
        let Some(failure) = setup.and_then(|s| crate::gates::judge_command(s).err()) else {
            return true;
        };
        let reason = FailReason::Effect {
            effect: "setup".into(),
            fault: Fault::new(FaultKind::Permanent, "", format!("{failure:?}")),
        };
        self.fail(cx, id, reason);
        false
    }

    /// The target branch conflicts with the order's work: back to the builder.
    fn conflicted(&mut self, cx: &mut Cx, id: &OrderId, paths: &[String]) {
        let text = conflict_text(paths);
        let why = Invalidation::Base;
        self.emit(cx, id, Event::Invalidated { why });
        self.emit(cx, id, Event::Findings { text, round: false });
        self.enter(cx, id, Station::Build);
    }

    /// Whether another order is ahead of `order` in the take-over queue of its target branch: one that runs its
    /// take-over now, or runs and entered the take-over before it. An order that waits, pauses or failed holds no
    /// place, so the queue goes on without it and it queues again when it goes on.
    pub(super) fn queued_behind(&self, order: &Order) -> bool {
        let Some(mine) = entered_take_over(order) else {
            return false;
        };
        self.orders.values().any(|other| {
            other.id() != order.id()
                && other.station() == Station::TakeOver
                && *other.condition() == Condition::Running
                && !other.finished()
                && !other.work().branch_kept()
                && !other.work().taken_over()
                && other.base().branch == order.base().branch
                && (!matches!(other.phase(), Phase::Queue | Phase::Idle)
                    || entered_take_over(other)
                        .is_some_and(|at| (at.wall, at.mono, other.id()) < (mine.wall, mine.mono, order.id())))
        })
    }
}

/// What the builder is told of a target branch that conflicts in `paths`.
fn conflict_text(paths: &[String]) -> String {
    format!(
        "Merging the target branch into the order's branch conflicts in:\n{}\nMerge it and resolve the conflicts.",
        paths.iter().map(|p| format!("- {p}")).collect::<Vec<_>>().join("\n")
    )
}

fn phase_op(phase: &Phase) -> Option<&OperationId> {
    match phase {
        Phase::Preparing { op }
        | Phase::Committing { op }
        | Phase::Merging { op }
        | Phase::TakingOver { op }
        | Phase::Cleaning { op }
        | Phase::Publishing { op }
        | Phase::Verifying { op } => Some(op),
        Phase::Idle
        | Phase::Slot
        | Phase::Predecessors
        | Phase::Parts
        | Phase::Freezing
        | Phase::Starting { .. }
        | Phase::Turn { .. }
        | Phase::Retrying
        | Phase::TurnScan
        | Phase::Refs
        | Phase::Diffing
        | Phase::Scanning
        | Phase::Gate { .. }
        | Phase::ReviewInput
        | Phase::Rejecting
        | Phase::Manifest
        | Phase::Queue
        | Phase::Comparing
        | Phase::PublishScan => None,
    }
}

/// When `order` last entered the take-over.
fn entered_take_over(order: &Order) -> Option<crate::time::Stamp> {
    order
        .visits()
        .iter()
        .rev()
        .find(|v| v.station == Station::TakeOver)
        .map(|v| v.at)
}

/// Where an order goes on when `action` did not happen: a commit is preceded by its secrets scan, rejected hunks are
/// reversed, everything else follows from the station.
pub(super) fn redo_phase(action: &Action) -> Phase {
    match action {
        Action::Commit { .. } => Phase::TurnScan,
        Action::RejectHunks { .. } => Phase::Rejecting,
        Action::PrepareWorktree { .. }
        | Action::MergeTarget { .. }
        | Action::TakeOver { .. }
        | Action::RemoveCheckpoints { .. }
        | Action::RemoveWorktree { .. }
        | Action::Push { .. }
        | Action::OpenChange { .. }
        | Action::CommentIssue { .. } => Phase::Idle,
    }
}

/// The name of an action in a failure reason.
fn action_name(action: &Action) -> &'static str {
    match action {
        Action::PrepareWorktree { .. } => "prepare worktree",
        Action::Commit { .. } => "commit",
        Action::RejectHunks { .. } => "reject hunks",
        Action::MergeTarget { .. } => "merge target",
        Action::TakeOver { .. } => "take over",
        Action::RemoveCheckpoints { .. } => "remove checkpoints",
        Action::RemoveWorktree { .. } => "remove worktree",
        Action::Push { .. } => "push",
        Action::OpenChange { .. } => "merge request",
        Action::CommentIssue { .. } => "comment",
    }
}

/// The hunks the last acceptance of `order` rejected, if any.
fn rejected_hunks(order: &Order) -> Option<Vec<crate::ids::HunkId>> {
    order
        .acceptance()
        .rejected()
        .filter(|h| !h.is_empty())
        .map(<[_]>::to_vec)
}
