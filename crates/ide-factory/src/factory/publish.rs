//! Publishing an order on the user's click only (E177, E164): the secrets scan of everything that goes out first, then
//! the push, the merge request and the issue's comment, each an operation with a target state on the service (C66).
//! Steps already done stay done, so trying again goes on where it stopped. After a restart the factory only verifies
//! what was begun; nothing more goes out until the user clicks again.

use super::ledger::Ledger;
use super::{Cx, Factory, Refused};
use crate::effect::Effect;
use crate::event::{Action, Event, OpResult, Phase};
use crate::gates::SecretScan;
use crate::ids::{OperationId, OrderId};
use crate::order::Order;
use crate::publish::{CHANGE_PLACEHOLDER, Outgoing, PublishFailure, PublishStep, marked, marker};
use crate::station::Station;

impl Factory {
    /// The user's click: with `fingerprint` G2 that keeps the branch and publishes once the order is done, without it
    /// publishing a done order whose branch was kept, or trying again.
    pub(super) fn publish(
        &mut self,
        cx: &mut Cx,
        id: &OrderId,
        fingerprint: Option<String>,
        rejected: Vec<crate::ids::HunkId>,
        texts: Outgoing,
    ) {
        if let Some(fingerprint) = fingerprint {
            if !self.ledger.acceptable(cx, id, &fingerprint) {
                return;
            }
            let partial = !rejected.is_empty();
            self.ledger.emit(cx, id, Event::Accepted { fingerprint, rejected });
            self.ledger.emit(cx, id, Event::BranchKept { dropped: false });
            self.ledger.emit(cx, id, Event::PublishRequested { texts });
            self.accepted_on(cx, id, partial);
            return;
        }
        if !self.ledger.known(cx, id) {
            return;
        }
        if !self.ledger.orders.get(id).is_some_and(Order::can_publish) {
            cx.refuse(Some(id), Refused::NotNow);
            return;
        }
        self.ledger.emit(cx, id, Event::PublishRequested { texts });
        self.ledger.publish_start(cx, id);
    }
}

impl Ledger {
    /// Has everything that is to go out scanned for secrets, the first step of every attempt.
    pub(super) fn publish_start(&mut self, cx: &mut Cx, id: &OrderId) {
        let Some(text) = self.orders.get(id).and_then(outgoing_text) else {
            return;
        };
        self.set_phase(cx, id, Phase::PublishScan);
        let run_id = self.start_run(id);
        cx.effect(Effect::ScanOutgoing {
            order: id.clone(),
            run_id,
            text,
        });
    }

    /// The scan of the outgoing text: only a clean one lets anything go out; without gitleaks nothing does (F75).
    pub(super) fn publish_scanned(
        &mut self,
        cx: &mut Cx,
        id: &OrderId,
        scan: Result<SecretScan, crate::checks::Cause>,
    ) {
        match scan {
            Ok(SecretScan::Clean) => self.publish_next(cx, id),
            Ok(SecretScan::NotInstalled) => self.publish_failed(cx, id, PublishFailure::ScanUnavailable),
            Ok(SecretScan::Found { count, .. }) => self.publish_failed(cx, id, PublishFailure::SecretsFound { count }),
            Err(why) => {
                let (step, fault) = (PublishStep::Push, why.fault());
                self.publish_failed(cx, id, PublishFailure::Step { step, fault });
            }
        }
    }

    /// Begins the first step not done yet: push, merge request, comment; with all done, publishing rests.
    pub(super) fn publish_next(&mut self, cx: &mut Cx, id: &OrderId) {
        let Some(order) = self.orders.get(id).filter(|o| o.work().publication().is_some()) else {
            return;
        };
        let action = match next_step(order) {
            Ok(Some(action)) => action,
            Ok(None) => return self.set_phase(cx, id, Phase::Idle),
            Err(failure) => return self.publish_failed(cx, id, failure),
        };
        let Some(op) = self.begin(cx, id, action.clone(), |op| Phase::Publishing { op }) else {
            return;
        };
        if let Some(effect) = self.orders.get(id).and_then(|order| carry_out(order, action, op)) {
            cx.effect(effect);
        }
    }

    /// A step's result: a failure stops publishing, success goes on to the next step.
    pub(super) fn published_step(&mut self, cx: &mut Cx, id: &OrderId, action: &Action, result: OpResult) {
        if let OpResult::Failed { fault } = result {
            let step = match action {
                Action::Push { .. } => PublishStep::Push,
                Action::OpenChange { .. } => PublishStep::Change,
                _ => PublishStep::Comment,
            };
            self.publish_failed(cx, id, PublishFailure::Step { step, fault });
            return;
        }
        self.set_phase(cx, id, Phase::Idle);
        self.publish_next(cx, id);
    }

    pub(super) fn publish_failed(&mut self, cx: &mut Cx, id: &OrderId, failure: PublishFailure) {
        self.emit(cx, id, Event::PublishFailed { failure });
        self.set_phase(cx, id, Phase::Idle);
    }

    /// After a restart: a step's target state is recorded as it was found, and publishing rests until the next click.
    pub(super) fn publish_verified(&mut self, cx: &mut Cx, id: &OrderId, op: OperationId, reached: Option<OpResult>) {
        match reached {
            Some(result) => self.emit(cx, id, Event::Finished { op, result }),
            None => self.emit(cx, id, Event::Dropped { op }),
        }
        self.set_phase(cx, id, Phase::Idle);
    }

    /// Once a G2 that asked for publishing has left the order done, publishing begins.
    pub(super) fn publish_when_done(&mut self, cx: &mut Cx, id: &OrderId) {
        let due = self.orders.get(id).is_some_and(|o| {
            o.station() == Station::Done
                && o.work().publication().is_some_and(|p| p.failure().is_none())
                && !o.published()
                && !o.publishing()
        });
        if due {
            self.publish_start(cx, id);
        }
    }
}

/// The first step of publishing `order` not done yet, `None` once everything is out.
fn next_step(order: &Order) -> Result<Option<Action>, PublishFailure> {
    let Some(publication) = order.work().publication() else {
        return Ok(None);
    };
    let (branch, marker) = (order.id().branch(), marker(order.id()));
    if !publication.pushed() {
        let commit = accepted_commit(order).ok_or(PublishFailure::NoAcceptedCommit)?;
        return Ok(Some(Action::Push { branch, commit }));
    }
    if publication.change().is_none() {
        let base = order.base().branch.clone();
        return Ok(Some(Action::OpenChange { branch, base, marker }));
    }
    let issue = order
        .options()
        .issue
        .as_ref()
        .filter(|_| publication.comment().is_none());
    Ok(issue.map(|issue| Action::CommentIssue {
        issue: issue.number,
        marker,
    }))
}

/// The effect that carries out the step `action` of publishing `order` as operation `op`.
fn carry_out(order: &Order, action: Action, op: OperationId) -> Option<Effect> {
    let publication = order.work().publication()?;
    let (id, texts) = (order.id().clone(), publication.texts());
    Some(match action {
        Action::Push { branch, commit } => Effect::Push {
            order: id,
            op,
            branch,
            commit,
        },
        Action::OpenChange { branch, base, marker } => Effect::OpenChange {
            title: texts.title().to_string(),
            body: marked(texts.body(), &id),
            order: id,
            op,
            branch,
            base,
            marker,
        },
        Action::CommentIssue { issue, marker } => {
            let text = texts.comment().replace(CHANGE_PLACEHOLDER, publication.change()?.url());
            Effect::CommentIssue {
                body: marked(&text, &id),
                order: id,
                op,
                issue,
                marker,
            }
        }
        _ => return None,
    })
}

/// The commit G2 accepted: the evidence's, which a kept branch still points at.
fn accepted_commit(order: &Order) -> Option<String> {
    order
        .review()
        .evidence()
        .map(|e| e.commit().to_string())
        .or_else(|| order.work().head().map(|(commit, _)| commit.to_string()))
        .filter(|c| !c.is_empty())
}

/// Everything that goes out, as one text for the scan: title, body and comment, markers included.
fn outgoing_text(order: &Order) -> Option<String> {
    let texts = order.work().publication()?.texts();
    let mut parts = vec![texts.title().to_string(), marked(texts.body(), order.id())];
    if order.options().issue.is_some() {
        parts.push(marked(texts.comment(), order.id()));
    }
    Some(parts.join("\n\n"))
}
