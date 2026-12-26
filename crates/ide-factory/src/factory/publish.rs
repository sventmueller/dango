//! Publishing an order on the user's click only (E177, E164): the secrets scan of everything that goes out first, then
//! the push, the merge request and the issue's comment, each an operation with a target state on the service (C66).
//! Steps already done stay done, so trying again goes on where it stopped. After a restart the factory only verifies
//! what was begun; nothing more goes out until the user clicks again.

use super::ledger::Ledger;
use super::{Cx, Factory, Refused};
use crate::effect::PublishEffect;
use crate::event::{Action, Event, OpResult, Phase};
use crate::gates::SecretScan;
use crate::ids::{BranchName, CommitHash, Fingerprint, Marker, OperationId, OrderId};
use crate::order::{Missing, Order};
use crate::publish::{CHANGE_PLACEHOLDER, Outgoing, PublishFailure, PublishStep, marked, marker};
use crate::station::Station;

impl Factory {
    /// The user's click: with `fingerprint` G2 that keeps the branch and publishes once the order is done, without it
    /// publishing a done order whose branch was kept, or trying again.
    pub(super) fn publish(
        &mut self,
        cx: &mut Cx,
        id: &OrderId,
        fingerprint: Option<Fingerprint>,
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
        let Some(order) = self.orders.get(id) else { return };
        let Some(text) = outgoing_text(order) else { return };
        let frozen = match order.configuration() {
            Ok(frozen) => frozen,
            Err(missing) => {
                let (step, fault) = (PublishStep::Push, missing.fault());
                return self.publish_failed(cx, id, PublishFailure::Step { step, fault });
            }
        };
        self.set_phase(cx, id, Phase::PublishScan);
        let run_id = self.start_run(id);
        cx.effect(PublishEffect::ScanOutgoing {
            order: id.clone(),
            run_id,
            text,
            frozen,
        });
    }

    /// The scan of the outgoing text: only a clean one lets anything go out; without gitleaks nothing does.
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
        let step = match next_step(order) {
            Ok(Some(step)) => step,
            Ok(None) => return self.set_phase(cx, id, Phase::Idle),
            Err(failure) => return self.publish_failed(cx, id, failure),
        };
        if let Some(op) = self.begin(cx, id, step.action(), |op| Phase::Publishing { op }) {
            cx.effect(step.effect(id.clone(), op));
        }
    }

    /// The result of `step`: a failure stops publishing, success goes on to the next one.
    pub(super) fn published_step(&mut self, cx: &mut Cx, id: &OrderId, step: PublishStep, result: OpResult) {
        if let OpResult::Failed { fault } = result {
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

/// A step of publishing with all it sends, so none begins that nothing carries out.
enum Outgoes {
    Push {
        branch: BranchName,
        commit: CommitHash,
    },
    Change {
        branch: BranchName,
        base: BranchName,
        marker: Marker,
        title: String,
        body: String,
    },
    Comment {
        issue: u64,
        marker: Marker,
        body: String,
    },
}

impl Outgoes {
    /// What the log keeps of it.
    fn action(&self) -> Action {
        match self {
            Outgoes::Push { branch, commit } => Action::Push {
                branch: branch.clone(),
                commit: commit.clone(),
            },
            Outgoes::Change {
                branch, base, marker, ..
            } => Action::OpenChange {
                branch: branch.clone(),
                base: base.clone(),
                marker: marker.clone(),
            },
            Outgoes::Comment { issue, marker, .. } => Action::CommentIssue {
                issue: *issue,
                marker: marker.clone(),
            },
        }
    }

    fn effect(self, order: OrderId, op: OperationId) -> PublishEffect {
        match self {
            Outgoes::Push { branch, commit } => PublishEffect::Push {
                order,
                op,
                branch,
                commit,
            },
            Outgoes::Change {
                branch,
                base,
                marker,
                title,
                body,
            } => PublishEffect::OpenChange {
                order,
                op,
                branch,
                base,
                title,
                body,
                marker,
            },
            Outgoes::Comment { issue, marker, body } => PublishEffect::CommentIssue {
                order,
                op,
                issue,
                body,
                marker,
            },
        }
    }
}

/// The first step of publishing `order` not done yet, `None` once everything is out.
fn next_step(order: &Order) -> Result<Option<Outgoes>, PublishFailure> {
    let Some(publication) = order.work().publication() else {
        return Ok(None);
    };
    let (branch, marker, texts) = (order.id().branch(), marker(order.id()), publication.texts());
    if !publication.pushed() {
        let commit = accepted_commit(order).ok_or(PublishFailure::NoAcceptedCommit)?;
        return Ok(Some(Outgoes::Push { branch, commit }));
    }
    let Some(change) = publication.change() else {
        let base = order.base().branch.clone().ok_or_else(|| PublishFailure::Step {
            step: PublishStep::Change,
            fault: Missing::Base.fault(),
        })?;
        return Ok(Some(Outgoes::Change {
            branch,
            base,
            marker,
            title: texts.title().to_string(),
            body: marked(texts.body(), order.id()),
        }));
    };
    let issue = order
        .options()
        .issue
        .as_ref()
        .filter(|_| publication.comment().is_none());
    Ok(issue.map(|issue| Outgoes::Comment {
        issue: issue.number,
        marker,
        body: marked(&texts.comment().replace(CHANGE_PLACEHOLDER, change.url()), order.id()),
    }))
}

/// The commit G2 accepted: the evidence's, which a kept branch still points at.
fn accepted_commit(order: &Order) -> Option<CommitHash> {
    let head = || order.work().head().map(|(commit, _)| commit);
    order
        .review()
        .evidence()
        .map(crate::evidence::Evidence::commit)
        .or_else(head)
        .cloned()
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
