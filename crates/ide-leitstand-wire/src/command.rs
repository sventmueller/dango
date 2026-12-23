//! What the user can tell the Leitstand, from a view here or a client.

use ide_core::json::named_field;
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
    /// A new order from the sheet (E185); it starts at the working copy's branch and HEAD.
    New(#[serde(with = "of_order")] NewOrder),
    /// G1: approve the specification.
    Approve(#[serde(with = "of_order")] OrderId),
    /// Comment the specification for the planner.
    CommentSpec {
        order: OrderId,
        text: String,
    },
    /// The user opened the order's diff, which G2 at class high needs first (R70).
    DiffOpened(#[serde(with = "of_order")] OrderId),
    /// G2: accept the evidence of `fingerprint`, without the `rejected` hunks (C55), named by their file and content
    /// in the diff of the order since its base.
    Accept {
        order: OrderId,
        /// The fingerprint of the evidence the user saw.
        fingerprint: String,
        rejected: Vec<HunkId>,
    },
    /// G2 with the order's branch kept instead of taken over (E177 without O2), without the `rejected` hunks.
    KeepBranch {
        order: OrderId,
        /// The fingerprint of the evidence the user saw.
        fingerprint: String,
        /// The hunks the user rejected.
        rejected: Vec<HunkId>,
    },
    /// Push the kept branch, open a merge request and comment the issue, with G2 when `fingerprint` is given (E177),
    /// which rejects the `rejected` hunks.
    Publish {
        order: OrderId,
        /// The fingerprint of the evidence the user saw, for G2 on the way.
        fingerprint: Option<String>,
        /// The hunks the user rejected.
        rejected: Vec<HunkId>,
        /// The texts of the merge request and the comment.
        texts: ide_factory::publish::Outgoing,
    },
    /// Send the order back to the builder with these words.
    BackToBuilder {
        order: OrderId,
        text: String,
    },
    /// New criteria, one per line (E184).
    ChangeCriteria {
        order: OrderId,
        text: String,
    },
    /// Change one of the order's options.
    ChangeOption {
        order: OrderId,
        change: OptionChange,
    },
    /// Take the order over by hand.
    ByHand(#[serde(with = "of_order")] OrderId),
    /// Hand an order taken over by hand back to the Leitstand.
    BackToLeitstand(#[serde(with = "of_order")] OrderId),
    /// The user edited the order's worktree in its review (E368), a new state to commit and review again.
    Edited(#[serde(with = "of_order")] OrderId),
    Abort(#[serde(with = "of_order")] OrderId),
    /// Delete the finished order with its log and kept reports.
    Delete(#[serde(with = "of_order")] OrderId),
    /// Resume one paused order, or all of them (E167).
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
    /// not refuse one themselves (C72).
    Decide {
        order: OrderId,
        request: RequestId,
        allow: bool,
    },
    /// Confirm the gate command set of this hash (E190).
    ConfirmGates(#[serde(with = "of_hash")] String),
    /// Take the change of the order's issue over (E176).
    TakeIssueChange(#[serde(with = "of_order")] OrderId),
    /// Confirm a loosening the workflow file asks for (E190).
    ConfirmLoosening(#[serde(with = "of_loosening")] Loosening),
    /// Answer the planner's questions, one answer per question (E221).
    AnswerQuestions {
        order: OrderId,
        /// One answer per question.
        answers: Vec<String>,
    },
    /// G1 of a split with the user's edits (E222).
    ApproveSplit {
        order: OrderId,
        /// The user's edits of the split.
        edits: Vec<ide_factory::split::SplitEdit>,
    },
}

impl Command {
    /// The command for `kind`, if that is one of the user's.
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
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests;
