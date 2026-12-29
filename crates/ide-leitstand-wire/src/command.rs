//! What the user can tell the Leitstand, from a view here or a client.

use ide_core::json::named_field;
use ide_factory::ids::{ConfirmationHash, Fingerprint};
use ide_factory::options::{NewOrder, OptionChange};
use ide_factory::workflow::rules::Loosening;
use ide_factory::{HunkId, InputKind, OrderId, RequestId};

named_field!(of_order, order);
named_field!(of_hash, hash);
named_field!(of_loosening, loosening);

/// What the user can tell the Leitstand.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Command {
    /// A new order from the sheet; it starts at the working copy's branch and HEAD.
    New(#[serde(with = "of_order")] NewOrder),
    /// G1: approve the specification.
    Approve(#[serde(with = "of_order")] OrderId),
    /// Comment the specification for the planner.
    CommentSpec {
        order: OrderId,
        text: String,
    },
    /// The user opened the order's diff, which G2 at class high needs first.
    DiffOpened(#[serde(with = "of_order")] OrderId),
    /// G2: accept the evidence of `fingerprint`, without the `rejected` hunks, named by their file and content in the
    /// diff of the order since its base.
    Accept {
        order: OrderId,
        /// The fingerprint of the evidence the user saw.
        fingerprint: Fingerprint,
        rejected: Vec<HunkId>,
    },
    /// G2 with the order's branch kept instead of taken over (E177 without O2), without the `rejected` hunks.
    KeepBranch {
        order: OrderId,
        /// The fingerprint of the evidence the user saw.
        fingerprint: Fingerprint,
        rejected: Vec<HunkId>,
    },
    /// Push the kept branch, open a merge request and comment the issue, with G2 when `fingerprint` is given, which
    /// rejects the `rejected` hunks.
    Publish {
        order: OrderId,
        /// The fingerprint of the evidence the user saw, for G2 on the way.
        fingerprint: Option<Fingerprint>,
        rejected: Vec<HunkId>,
        /// The texts of the merge request and the comment.
        texts: ide_factory::publish::Outgoing,
    },
    BackToBuilder {
        order: OrderId,
        text: String,
    },
    /// New criteria, one per line.
    ChangeCriteria {
        order: OrderId,
        text: String,
    },
    ChangeOption {
        order: OrderId,
        change: OptionChange,
    },
    ByHand(#[serde(with = "of_order")] OrderId),
    BackToLeitstand(#[serde(with = "of_order")] OrderId),
    /// The user edited the order's worktree in its review, a new state to commit and review again.
    Edited(#[serde(with = "of_order")] OrderId),
    Abort(#[serde(with = "of_order")] OrderId),
    /// Delete the finished order with its log and kept reports.
    Delete(#[serde(with = "of_order")] OrderId),
    /// Resume one paused order, or all of them.
    Resume(#[serde(with = "of_order")] Option<OrderId>),
    /// Let a wait pass, such as a ref change or a changed agent configuration.
    Continue(#[serde(with = "of_order")] OrderId),
    /// Answer a question of the order's session in the user's words.
    Answer {
        order: OrderId,
        request: RequestId,
        text: String,
    },
    /// Allow or refuse a permission request outside the order's bounds, which reaches the user as long as orders may
    /// not refuse one themselves.
    Decide {
        order: OrderId,
        request: RequestId,
        allow: bool,
    },
    /// Confirm the gate command set of this hash.
    ConfirmGates(#[serde(with = "of_hash")] ConfirmationHash),
    TakeIssueChange(#[serde(with = "of_order")] OrderId),
    /// Confirm a loosening the workflow file asks for.
    ConfirmLoosening(#[serde(with = "of_loosening")] Loosening),
    /// Answer the planner's questions, one answer per question.
    AnswerQuestions {
        order: OrderId,
        /// One answer per question.
        answers: Vec<String>,
    },
    /// G1 of a split with the user's edits.
    ApproveSplit {
        order: OrderId,
        edits: Vec<ide_factory::split::SplitEdit>,
    },
}

impl Command {
    /// The order it is for; `None` where it concerns the folder, every order or a new one.
    pub fn order(&self) -> Option<&OrderId> {
        match self {
            Command::Approve(order)
            | Command::DiffOpened(order)
            | Command::ByHand(order)
            | Command::BackToLeitstand(order)
            | Command::Edited(order)
            | Command::Abort(order)
            | Command::Delete(order)
            | Command::Continue(order)
            | Command::TakeIssueChange(order)
            | Command::CommentSpec { order, .. }
            | Command::Accept { order, .. }
            | Command::KeepBranch { order, .. }
            | Command::Publish { order, .. }
            | Command::BackToBuilder { order, .. }
            | Command::ChangeCriteria { order, .. }
            | Command::ChangeOption { order, .. }
            | Command::Answer { order, .. }
            | Command::Decide { order, .. }
            | Command::AnswerQuestions { order, .. }
            | Command::ApproveSplit { order, .. } => Some(order),
            Command::Resume(order) => order.as_ref(),
            Command::New(_) | Command::ConfirmGates(_) | Command::ConfirmLoosening(_) => None,
        }
    }

    /// The command for `kind`, if that is one a view sends as such; a new order comes as [`super::Call::New`].
    pub fn of(kind: InputKind) -> Option<Command> {
        Some(match kind {
            InputKind::Approve(id) => Command::Approve(id),
            InputKind::CommentSpec(id, text) => Command::CommentSpec { order: id, text },
            InputKind::DiffOpened(id) => Command::DiffOpened(id),
            InputKind::Accept {
                order,
                fingerprint,
                rejected,
            } => Command::Accept {
                order,
                fingerprint,
                rejected,
            },
            InputKind::KeepBranch {
                order,
                fingerprint,
                rejected,
            } => Command::KeepBranch {
                order,
                fingerprint,
                rejected,
            },
            InputKind::Publish {
                order,
                fingerprint,
                rejected,
                texts,
            } => Command::Publish {
                order,
                fingerprint,
                rejected,
                texts,
            },
            InputKind::BackToBuilder(id, text) => Command::BackToBuilder { order: id, text },
            InputKind::ChangeCriteria(id, text) => Command::ChangeCriteria { order: id, text },
            InputKind::ChangeOption(id, change) => Command::ChangeOption { order: id, change },
            InputKind::ByHand(id) => Command::ByHand(id),
            InputKind::BackToLeitstand(id) => Command::BackToLeitstand(id),
            InputKind::Edited(id) => Command::Edited(id),
            InputKind::Abort(id) => Command::Abort(id),
            InputKind::Delete(id) => Command::Delete(id),
            InputKind::Resume(id) => Command::Resume(id),
            InputKind::Continue(id) => Command::Continue(id),
            InputKind::Answer { order, request, text } => Command::Answer { order, request, text },
            InputKind::ConfirmGates(hash) => Command::ConfirmGates(hash),
            InputKind::TakeIssueChange(id) => Command::TakeIssueChange(id),
            InputKind::AnswerQuestions { order, answers } => Command::AnswerQuestions { order, answers },
            InputKind::ApproveSplit { order, edits } => Command::ApproveSplit { order, edits },
            InputKind::NewOrder { .. }
            | InputKind::IssueRead { .. }
            | InputKind::ServiceRead { .. }
            | InputKind::Rules(_)
            | InputKind::Agents(_)
            | InputKind::Quota(_)
            | InputKind::Day(_)
            | InputKind::Metrics(_)
            | InputKind::Session(..)
            | InputKind::SessionStarted { .. }
            | InputKind::SessionFailed { .. }
            | InputKind::Done { .. }
            | InputKind::Verified { .. }
            | InputKind::Frozen(..)
            | InputKind::Scanned(..)
            | InputKind::Refs(..)
            | InputKind::Diff(..)
            | InputKind::GateDone { .. }
            | InputKind::ReviewInput(..)
            | InputKind::Manifest(..)
            | InputKind::Compared(..)
            | InputKind::LogFailed(_)
            | InputKind::Sleep
            | InputKind::Wake
            | InputKind::Battery(_)
            | InputKind::Windows(_)
            | InputKind::Quit
            | InputKind::Tick => return None,
        })
    }
}

#[cfg(test)]
mod tests;
