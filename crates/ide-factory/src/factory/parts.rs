//! Split orders (E222): G1 approves the planner's split as the user edited it, the parent gives up its worktree, and
//! each part becomes an ordinary order that starts once the parts it builds on are taken over, on the base they left
//! behind. A part whose predecessor stopped waits; the others go on. The parent is done once every part is finished,
//! and its budget holds for all of them together.

use std::collections::BTreeMap;

use super::ledger::Scratch;
use super::{Cx, Factory, Refused};
use crate::budget::{Budget, Spend};
use crate::criteria::renumber;
use crate::effect::{AppEffect, Notice};
use crate::event::{BaseRef, Event, OrderOptions, Phase};
use crate::ids::{BranchName, CommitHash, OrderId};
use crate::log::{LOG_VERSION, LogEntry};
use crate::options::Flow;
use crate::order::Order;
use crate::split::{Part, PartOf, SplitEdit, edit_split, part_spec};
use crate::station::{Condition, PauseReason, PredecessorStop, Station, WaitReason};
use crate::time::Stamp;
use crate::workflow::rules::Rules;

/// Whether a sub-order's predecessors let it start.
enum Gate {
    /// All of them are taken over.
    Ready,
    /// Some still run or wait.
    Wait,
    Held(OrderId, PredecessorStop),
}

/// The family relations of a factory's orders: a split order's sub-orders, a sub-order's parent and predecessors.
pub struct Families<'a> {
    orders: &'a BTreeMap<OrderId, Order>,
    rules: &'a Rules,
}

impl<'a> Families<'a> {
    pub fn of(factory: &'a Factory) -> Families<'a> {
        Families::over(&factory.ledger.orders, factory.regime.rules())
    }

    /// The families of `orders`, whose budgets default to those of `rules`.
    pub(super) fn over(orders: &'a BTreeMap<OrderId, Order>, rules: &'a Rules) -> Families<'a> {
        Families { orders, rules }
    }

    /// The rule set whose budgets hold where an order sets none.
    pub(super) fn rules(&self) -> &'a Rules {
        self.rules
    }

    /// The orders `parent` was split into, in the split's order.
    pub fn children_of(&self, parent: &OrderId) -> Vec<&'a Order> {
        self.orders
            .get(parent)
            .map(|o| {
                o.family()
                    .children()
                    .iter()
                    .filter_map(|c| self.orders.get(c))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn parent_of(&self, child: &OrderId) -> Option<&'a Order> {
        let part = self.orders.get(child)?.options().part()?;
        self.orders.get(&part.parent)
    }

    /// The sub-orders `child` waits for, taken over or not.
    pub fn predecessors(&self, child: &OrderId) -> Vec<&'a Order> {
        self.orders
            .get(child)
            .and_then(|o: &Order| o.options().part())
            .map(|p| p.after.iter().filter_map(|a| self.orders.get(a)).collect())
            .unwrap_or_default()
    }

    /// The first sub-order of `parent` that waits for G2, which the parent's tab offers next.
    pub fn next_acceptance(&self, parent: &OrderId) -> Option<&'a Order> {
        self.children_of(parent)
            .into_iter()
            .find(|c| *c.condition() == Condition::Waiting(WaitReason::Acceptance))
    }

    /// What order `id` and, for a split order, all its sub-orders spent together.
    pub fn family_spend(&self, id: &OrderId) -> Spend {
        let Some(order) = self.orders.get(id) else {
            return Spend::default();
        };
        let mut spend = *order.accounts().spend();
        for child in order.family().children().iter().filter_map(|c| self.orders.get(c)) {
            spend.add(child.accounts().spend());
        }
        spend
    }

    /// The budget `order` spends against and what counts against it: a sub-order shares its parent's.
    pub fn budget_of(&self, order: &Order) -> (Budget, Spend) {
        let owner = order
            .options()
            .part()
            .and_then(|p| self.orders.get(&p.parent))
            .unwrap_or(order);
        let budget = owner
            .options()
            .budget
            .clone()
            .unwrap_or_else(|| self.rules.budgets().order().clone());
        (budget, self.family_spend(owner.id()))
    }
}

/// Adds the order a `Created` event makes, as the first entry of its log.
pub(super) fn insert_order(factory: &mut Factory, cx: &mut Cx, id: &OrderId, event: Event) -> bool {
    let Some(mut created) = Order::create(id.clone(), cx.now, &event) else {
        return false;
    };
    let entry = LogEntry {
        v: LOG_VERSION,
        order: id.clone(),
        seq: 0,
        at: cx.now,
        event,
    };
    created.apply(&entry);
    cx.step.log.push(entry);
    factory.ledger.orders.insert(id.clone(), created);
    factory.ledger.scratch.insert(id.clone(), Scratch::default());
    true
}

/// G1 for a split with the user's `edits`: the parts become orders, and the parent gives up its worktree.
pub(super) fn approve_split(factory: &mut Factory, cx: &mut Cx, id: &OrderId, edits: &[SplitEdit]) {
    let waits = |o: &Order| *o.condition() == Condition::Waiting(WaitReason::SplitApproval);
    if !factory.ledger.fitting(cx, id, waits) {
        return;
    }
    let Some(proposal) = factory
        .ledger
        .orders
        .get(id)
        .and_then(|o: &Order| o.family().proposed_split())
    else {
        cx.refuse(Some(id), Refused::NotNow);
        return;
    };
    let parts = match edit_split(proposal, edits) {
        Ok(parts) => parts,
        Err(problem) => {
            cx.refuse(Some(id), Refused::Split { problem });
            return;
        }
    };
    let children: Vec<OrderId> = (1..=parts.len()).map(|n| OrderId(format!("{id}-{n}"))).collect();
    if children.iter().any(|c| factory.ledger.orders.contains_key(c)) {
        cx.refuse(Some(id), Refused::Exists);
        return;
    }
    factory.ledger.emit(
        cx,
        id,
        Event::SplitApproved {
            parts: parts.clone(),
            children: children.clone(),
        },
    );
    for (index, part) in parts.iter().enumerate() {
        create_part(factory, cx, id, index, part, &children);
    }
    factory.ledger.run(cx, id);
    factory.cleanup_next(cx, id, false);
}

/// The order of `part`, whose G1 was the split's: its specification is the part, approved.
fn create_part(factory: &mut Factory, cx: &mut Cx, parent: &OrderId, index: usize, part: &Part, children: &[OrderId]) {
    let (Some(order), Some(child)) = (factory.ledger.orders.get(parent), children.get(index)) else {
        return;
    };
    let link = PartOf {
        parent: parent.clone(),
        index,
        after: part.after.iter().filter_map(|a| children.get(*a).cloned()).collect(),
        parent_goal: order.goal().to_string(),
        foreign: order.options().issue.is_some(),
        comment: part.comment.clone(),
    };
    let base = order.base();
    let landed = base
        .branch
        .as_ref()
        .and_then(|branch| newest_base(factory, branch, order.created()));
    let options = OrderOptions {
        risk: order.options().risk,
        scope: part.paths.clone(),
        budget: None,
        casting: order.options().casting.clone(),
        skip_spec_approval: false,
        issue: None,
        rule_proposal: false,
        flow: Flow::Direct,
        attachments: order.options().attachments.clone(),
        part: Some(Box::new(link)),
        automation: None,
        services: None,
        elsewhere: None,
    };
    let event = Event::Created {
        title: part.title.clone(),
        goal: if part.goal.is_empty() {
            part.title.clone()
        } else {
            part.goal.clone()
        },
        criteria: renumber(&[], part.criteria.clone()),
        options,
        base: BaseRef {
            branch: base.branch.clone(),
            commit: landed.or_else(|| base.commit.clone()),
        },
        stage: order.stage(),
    };
    let markdown = part_spec(order.title(), part);
    let child = child.clone();
    if !insert_order(factory, cx, &child, event) {
        return;
    }
    factory.ledger.emit(
        cx,
        &child,
        Event::Specified {
            markdown: markdown.clone(),
            risk: part.risk,
        },
    );
    cx.effect(AppEffect::WriteSpec {
        order: child.clone(),
        markdown,
    });
    factory.ledger.emit(cx, &child, Event::Approved);
}

/// The commit the latest take-over into `branch` since `since` made, the base a sub-order starts from.
fn newest_base(factory: &Factory, branch: &BranchName, since: Stamp) -> Option<CommitHash> {
    let key = |at: Stamp| (at.wall, at.mono);
    factory
        .ledger
        .orders
        .values()
        .filter(|o| o.base().branch.as_ref() == Some(branch))
        .filter_map(|o: &Order| o.family().landed())
        .filter(|(_, at)| key(*at) >= key(since))
        .max_by_key(|(_, at)| key(*at))
        .map(|(commit, _)| commit.clone())
}

fn gate(factory: &Factory, order: &Order) -> Gate {
    let Some(part) = order.options().part() else {
        return Gate::Ready;
    };
    let mut waiting = false;
    for after in &part.after {
        let Some(before) = factory.ledger.orders.get(after) else {
            continue;
        };
        if before.work().taken_over() {
            continue;
        }
        let stop = match before.condition() {
            _ if before.work().branch_kept() => Some(PredecessorStop::BranchKept),
            Condition::Aborted => Some(PredecessorStop::Aborted),
            Condition::Failed(_) => Some(PredecessorStop::Failed),
            _ => None,
        };
        match stop {
            Some(stop) => return Gate::Held(after.clone(), stop),
            None => waiting = true,
        }
    }
    if waiting { Gate::Wait } else { Gate::Ready }
}

/// Whether sub-order `id` may leave intake: its predecessors are taken over, and it moved onto the base they left.
pub(super) fn predecessors_done(factory: &mut Factory, cx: &mut Cx, id: &OrderId) -> bool {
    let Some(order) = factory.ledger.orders.get(id) else {
        return false;
    };
    if order.options().part().is_none() {
        return true;
    }
    match gate(factory, order) {
        Gate::Wait => {
            factory.ledger.set_phase(cx, id, Phase::Predecessors);
            false
        }
        Gate::Held(order, stop) => {
            factory.ledger.set_phase(cx, id, Phase::Idle);
            factory.ledger.set_condition(
                cx,
                id,
                Condition::Waiting(WaitReason::PredecessorStopped { order, stop }),
            );
            false
        }
        Gate::Ready => {
            let newer = (order.base().branch.as_ref())
                .and_then(|branch| newest_base(factory, branch, order.created()))
                .filter(|base| order.base().commit.as_ref() != Some(base));
            if let Some(base) = newer {
                factory.ledger.emit(cx, id, Event::Rebased { base });
            }
            if factory.ledger.orders.get(id).map(Order::phase) == Some(Phase::Predecessors) {
                factory.ledger.set_phase(cx, id, Phase::Idle);
            }
            true
        }
    }
}

/// The next step of a split order: its worktree goes, then it waits for its parts.
pub(super) fn parts_next(factory: &mut Factory, cx: &mut Cx, id: &OrderId) {
    let Some(order) = factory.ledger.orders.get(id) else {
        return;
    };
    if order.work().worktree().is_some() || !order.work().checkpoints_removed() {
        factory.cleanup_next(cx, id, false);
    } else {
        factory.ledger.set_phase(cx, id, Phase::Parts);
    }
}

/// After every input: sub-orders held by a predecessor go on once it does, and split orders whose parts are all
/// finished are done, whatever paused them meanwhile.
pub(super) fn release_parts(factory: &mut Factory, cx: &mut Cx) {
    let held: Vec<OrderId> = factory
        .ledger
        .orders
        .values()
        .filter(|o| matches!(o.condition(), Condition::Waiting(WaitReason::PredecessorStopped { .. })))
        .map(|o| o.id().clone())
        .collect();
    for id in held {
        let Some(order) = factory.ledger.orders.get(&id) else {
            continue;
        };
        match gate(factory, order) {
            Gate::Held(order, stop) => {
                let condition = Condition::Waiting(WaitReason::PredecessorStopped { order, stop });
                factory.ledger.set_condition(cx, &id, condition);
            }
            Gate::Ready | Gate::Wait => {
                factory.ledger.run(cx, &id);
                factory.ledger.set_phase(cx, &id, Phase::Idle);
            }
        }
    }
    let parents: Vec<OrderId> = factory
        .ledger
        .orders
        .values()
        .filter(|o| o.family().is_parent() && !o.finished() && o.phase() == Phase::Parts)
        .filter(|o| {
            o.family()
                .children()
                .iter()
                .all(|c| factory.ledger.orders.get(c).is_none_or(Order::finished))
        })
        .map(|o| o.id().clone())
        .collect();
    for id in parents {
        finish_parent(factory, cx, &id);
    }
}

/// Every part is finished: the split order is done if a part was taken over or its branch kept, else aborted.
fn finish_parent(factory: &mut Factory, cx: &mut Cx, id: &OrderId) {
    let Some(order) = factory.ledger.orders.get(id) else {
        return;
    };
    let any_done = order.family().children().iter().any(|c| {
        factory
            .ledger
            .orders
            .get(c)
            .is_none_or(|o| o.station() == Station::Done && *o.condition() != Condition::Aborted)
    });
    if any_done {
        factory.ledger.run(cx, id);
        factory.ledger.enter(cx, id, Station::Done);
        cx.effect(AppEffect::Notify {
            order: id.clone(),
            notice: Notice::Done,
        });
    } else {
        factory.ledger.set_phase(cx, id, Phase::Idle);
        factory.ledger.set_condition(cx, id, Condition::Aborted);
    }
}

/// Aborts the unfinished parts of `id`, which was aborted.
pub(super) fn abort_parts(factory: &mut Factory, cx: &mut Cx, id: &OrderId) {
    let children = factory
        .ledger
        .orders
        .get(id)
        .map(|o| o.family().children().to_vec())
        .unwrap_or_default();
    for child in children {
        if factory
            .ledger
            .orders
            .get(&child)
            .is_some_and(|o| !o.finished() && !o.newer())
        {
            factory.ledger.stop_work(cx, &child);
            factory.ledger.set_condition(cx, &child, Condition::Aborted);
            factory.cleanup_next(cx, &child, false);
        }
    }
}

/// Lets the user start sub-order `id` without the predecessor that stopped.
pub(super) fn drop_predecessor(factory: &mut Factory, cx: &mut Cx, id: &OrderId, order: OrderId) {
    factory.ledger.emit(cx, id, Event::DependencyDropped { order });
    factory.ledger.run(cx, id);
    factory.ledger.set_phase(cx, id, Phase::Idle);
    factory.advance(cx, id);
}

/// Resumes the parts of `id` that paused for the shared budget, after its budget changed.
pub(super) fn resume_budget_parts(factory: &mut Factory, cx: &mut Cx, id: &OrderId) {
    let paused: Vec<OrderId> = Families::of(factory)
        .children_of(id)
        .into_iter()
        .filter(|o| matches!(o.condition(), Condition::Paused(PauseReason::Budget { .. })))
        .map(|o| o.id().clone())
        .collect();
    for child in paused {
        factory.resume(cx, &child);
    }
}

/// The goal a sub-order's builder reads: its own, then the whole order's for context, and the user's comment from G1.
pub(super) fn part_goal(goal: &str, part: &PartOf) -> String {
    let whole = if part.foreign {
        crate::prompt::untrusted("the goal of the whole order, from an issue", &part.parent_goal)
    } else {
        part.parent_goal.clone()
    };
    let mut text = format!(
        "{goal}\n\n## The whole order\n\nThis order is sub-order {} of a larger order that was split. Carry out only \
         this sub-order; other sub-orders do the rest. The whole order's goal, for context:\n\n{whole}",
        part.index + 1
    );
    if let Some(comment) = &part.comment {
        text.push_str(&format!("\n\n## The user's comment on this sub-order\n\n{comment}"));
    }
    text
}
