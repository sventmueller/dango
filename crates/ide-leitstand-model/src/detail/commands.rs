//! The commands of an order: their titles, which of them fit where the order stands, and which its tab puts first.

use std::collections::BTreeSet;

use ide_factory::ids::BranchName;
use ide_factory::order::Order;
use ide_factory::station::{Condition, RiskClass, Station, WaitReason};
use splat_i18n::t;

use super::{AcceptBlock, ForgeAccess};

/// A command of an order, from its tab, the panel's and the table's menus and "Ablage ▸ Auftrag".
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Command {
    /// G1.
    Approve,
    /// G2, with the sections the user rejected.
    Accept,
    /// G2 that keeps the branch and then publishes it as a merge request.
    AcceptAsChange,
    /// G2 without the take-over: the order's branch stays, its worktree goes (E177 without O2).
    KeepBranch,
    /// Shows the diff, which G2 at class high needs first.
    OpenDiff,
    /// Opens the session of the current role to read.
    OpenSession,
    /// Opens the Markdown files the specification's path scope names in the editor, as the order wrote them in its
    /// worktree or, once it is done, as the take-over kept them.
    OpenReport,
    /// Opens a terminal in the order's worktree.
    OpenTerminal,
    /// Pushes the kept branch, opens a merge request and comments the order's issue, or goes on where that stopped.
    Publish,
    /// Opens the merge request publishing opened or found, in the browser tab.
    ShowChange,
    /// Opens the forge's page for a new merge request of the branch the order's work is on, in the browser tab (E77,
    /// E177 without O2).
    MergeRequest,
    /// Back to the builder with a comment.
    BackToBuilder,
    /// New criteria, one per line.
    ChangeCriteria,
    /// The user takes the station over.
    ByHand,
    /// The station goes back to the Leitstand.
    BackToLeitstand,
    /// Goes on after a pause.
    Resume,
    /// Lets a wait or a failure pass.
    Continue,
    /// Removes the worktree and ends the order, after a sheet.
    Abort,
    /// Deletes the finished order with its log and kept reports, after a sheet.
    Delete,
}

impl Command {
    /// Every command, in the order the tab and the menus list them.
    pub const ALL: [Command; 19] = [
        Command::Approve,
        Command::Accept,
        Command::AcceptAsChange,
        Command::KeepBranch,
        Command::OpenDiff,
        Command::OpenSession,
        Command::OpenReport,
        Command::OpenTerminal,
        Command::Publish,
        Command::ShowChange,
        Command::MergeRequest,
        Command::BackToBuilder,
        Command::ChangeCriteria,
        Command::ByHand,
        Command::BackToLeitstand,
        Command::Resume,
        Command::Continue,
        Command::Abort,
        Command::Delete,
    ];

    /// Its title on a button and in a menu; "…" where a dialog asks for more.
    pub fn title(self) -> &'static str {
        match self {
            Command::Approve => t("Freigeben"),
            Command::Accept => t("Abnehmen"),
            Command::AcceptAsChange => t("Abnehmen und Merge Request"),
            Command::KeepBranch => t("Abnehmen und Branch behalten"),
            Command::Publish => t("Als Merge Request"),
            Command::ShowChange => t("Merge Request öffnen"),
            Command::MergeRequest => t("Merge Request anlegen"),
            Command::OpenDiff => t("Diff öffnen"),
            Command::OpenSession => t("Sitzung öffnen"),
            Command::OpenReport => t("Bericht öffnen"),
            Command::OpenTerminal => t("Im Terminal öffnen"),
            Command::BackToBuilder => t("Zurück an den Builder …"),
            Command::ChangeCriteria => t("Kriterien ändern …"),
            Command::ByHand => t("Von Hand weiter"),
            Command::BackToLeitstand => t("Zurück an die Software Factory"),
            Command::Resume => t("Auftrag fortsetzen"),
            Command::Continue => t("Weiter"),
            Command::Abort => t("Auftrag abbrechen …"),
            Command::Delete => t("Auftrag löschen …"),
        }
    }

    /// Whether it opens something and leaves the order as it is.
    fn only_shows(self) -> bool {
        matches!(
            self,
            Command::OpenDiff
                | Command::OpenSession
                | Command::OpenReport
                | Command::OpenTerminal
                | Command::ShowChange
                | Command::MergeRequest
        )
    }

    /// Its place in [`Command::ALL`], the tag of its controls.
    pub fn tag(self) -> isize {
        let index = Command::ALL.iter().position(|c| *c == self).unwrap_or(0);
        isize::try_from(index).unwrap_or(0)
    }

    pub fn of_tag(tag: isize) -> Option<Command> {
        Command::ALL.get(usize::try_from(tag).ok()?).copied()
    }
}

/// Which commands fit `order` now, as `ide_factory`'s factory takes them, and what keeps G2 back.
pub(super) fn commands(order: &Order) -> (BTreeSet<Command>, Option<AcceptBlock>) {
    let condition = order.condition();
    let open = !order.finished();
    let waiting = |reason: &dyn Fn(&WaitReason) -> bool| matches!(condition, Condition::Waiting(r) if reason(r));
    let valid = order.review().evidence().is_some_and(|e| e.invalid().is_none());
    let accept_block = if !waiting(&|r| *r == WaitReason::Acceptance) {
        None
    } else if !valid {
        Some(AcceptBlock::NoValidEvidence)
    } else if order.risk() == RiskClass::High && !order.review().diff_opened() {
        Some(AcceptBlock::OpenDiffFirst)
    } else {
        None
    };
    let fits = [
        (
            Command::Approve,
            waiting(&|r| {
                matches!(
                    r,
                    WaitReason::SpecApproval | WaitReason::LateSpecApproval | WaitReason::SplitApproval
                )
            }),
        ),
        (
            Command::Accept,
            waiting(&|r| *r == WaitReason::Acceptance) && accept_block.is_none(),
        ),
        (
            Command::KeepBranch,
            waiting(&|r| *r == WaitReason::Acceptance) && accept_block.is_none(),
        ),
        (Command::MergeRequest, merge_branch(order).is_some()),
        (
            Command::ShowChange,
            order.work().publication().is_some_and(|p| p.change().is_some()),
        ),
        (Command::OpenDiff, order.work().head().is_some()),
        (Command::OpenSession, order.current().is_some()),
        (
            Command::OpenReport,
            (order.work().worktree().is_some() || order.station() == Station::Done)
                && !ide_factory::reports::named(&order.options().scope).is_empty(),
        ),
        (Command::OpenTerminal, order.work().worktree().is_some()),
        (
            Command::BackToBuilder,
            open && order.reached() >= Station::Build && order.station() != Station::TakeOver,
        ),
        (Command::ChangeCriteria, open && order.station() != Station::TakeOver),
        (
            Command::ByHand,
            open && matches!(order.station(), Station::Build | Station::Review)
                && !waiting(&|r| *r == WaitReason::ByHand),
        ),
        (Command::BackToLeitstand, waiting(&|r| *r == WaitReason::ByHand)),
        (Command::Resume, matches!(condition, Condition::Paused(_))),
        (
            Command::Continue,
            matches!(condition, Condition::Failed(_)) || waiting(&passes) || order.cleanup_due(),
        ),
        (Command::Abort, open),
        (
            Command::Delete,
            order.finished() && order.phase() == ide_factory::event::Phase::Idle && !order.work().left_behind(),
        ),
    ];
    let enabled = fits
        .into_iter()
        .filter(|(command, fits)| *fits && (!order.newer() || command.only_shows()))
        .map(|(command, _)| command)
        .collect();
    (enabled, accept_block)
}

/// The commands of publishing that fit `order` as the factory takes them: G2 with publishing while G2 can be given,
/// publishing a done order whose branch was kept until everything is out, or again after it stopped.
pub(super) fn publish_fits(order: &Order, accept_block: Option<AcceptBlock>) -> Vec<Command> {
    let acceptable = *order.condition() == Condition::Waiting(WaitReason::Acceptance)
        && accept_block.is_none()
        && order.review().evidence().is_some_and(|e| e.invalid().is_none());
    [
        (Command::AcceptAsChange, acceptable),
        (Command::Publish, order.can_publish()),
    ]
    .into_iter()
    .filter(|(_, fits)| *fits && !order.newer())
    .map(|(command, _)| command)
    .collect()
}

/// Whether a merge request page for `branch` has something to compare: a page of the remote's service exists and the
/// branch is not the one the service merges into by default, which a take-over into it already holds.
pub(super) fn merge_request_leads_somewhere(
    branch: Option<&BranchName>,
    default_branch: Option<&BranchName>,
    forge: &ForgeAccess,
) -> bool {
    let has_remote = !matches!(forge, ForgeAccess::Unknown | ForgeAccess::NoRemote);
    branch.is_some() && has_remote && branch != default_branch
}

/// The branch a merge request of the done `order` brings in: the kept branch, or the base it was taken over into.
pub(super) fn merge_branch(order: &Order) -> Option<BranchName> {
    if order.station() != Station::Done {
        None
    } else if order.work().branch_kept() {
        Some(order.id().branch())
    } else if order.work().taken_over() {
        order.base().branch.clone()
    } else {
        None
    }
}

/// The next step among the commands `can` lets through: the diff while G2 at class high waits for it, else the first
/// that moves the order on.
pub(super) fn primary(can: &dyn Fn(Command) -> bool, accept_block: Option<AcceptBlock>) -> Option<Command> {
    if accept_block == Some(AcceptBlock::OpenDiffFirst) && can(Command::OpenDiff) {
        return Some(Command::OpenDiff);
    }
    [
        Command::Approve,
        Command::Accept,
        Command::BackToLeitstand,
        Command::Resume,
        Command::Continue,
        Command::Publish,
        Command::ShowChange,
        Command::MergeRequest,
    ]
    .into_iter()
    .find(|c| can(*c))
}

/// The commands beside the next step: G2 with a merge request, the diff and the session, "Kriterien ändern …" while
/// the builder objects to the criteria, the report while G2 waits and once the order is done, and a terminal in the
/// worktree while G2 waits.
pub(super) fn companions(
    can: &dyn Fn(Command) -> bool,
    accept_block: Option<AcceptBlock>,
    objection: bool,
) -> Vec<Command> {
    let first = primary(can, accept_block);
    let accepting = can(Command::Accept) || accept_block.is_some();
    [
        (Command::ChangeCriteria, objection),
        (Command::OpenReport, accepting || can(Command::Delete)),
        (Command::OpenTerminal, accepting),
        (Command::AcceptAsChange, true),
        (Command::OpenDiff, true),
        (Command::OpenSession, true),
    ]
    .into_iter()
    .filter(|(command, fits)| *fits && can(*command) && Some(*command) != first)
    .map(|(command, _)| command)
    .collect()
}

/// Whether "Weiter" lets the wait for `reason` pass, as the factory's `Continue` does.
fn passes(reason: &WaitReason) -> bool {
    matches!(
        reason,
        WaitReason::AgentConfigChanged { .. }
            | WaitReason::CriteriaObjection { .. }
            | WaitReason::LateSpecApproval
            | WaitReason::RefsChanged { .. }
            | WaitReason::Unclear
            | WaitReason::GateCommandsChanged
            | WaitReason::ReviewRoundsSpent
            | WaitReason::CancelledTurn
            | WaitReason::NoAgent
            | WaitReason::NoReviewer
            | WaitReason::TakeOverBlocked { .. }
            | WaitReason::Clarification { .. }
            | WaitReason::PredecessorStopped { .. }
    )
}
