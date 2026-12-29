//! What an order's log records (E167): every change of an order is one [`Event`], and the order's state is nothing
//! but these events applied in turn, so restoring after a restart replays the same events the running factory
//! applied.

use serde::{Deserialize, Serialize};

use crate::budget::{Budget, Spend, UsageReport};
use crate::choices::{OptionChange, RiskChoice};
use crate::criteria::Criterion;
use crate::evidence::{Deviation, Evidence, GateRecord, Invalidation};
use crate::ids::{
    BranchName, CheckpointThreadName, CommitHash, Fingerprint, FrozenDir, HunkId, Marker, OperationId, PromptId,
    RequestId, ResumeId, Revision, SessionKey, TreeHash, WorktreePath, empty_as_none,
};
use crate::limits::Overdue;
use crate::publish::PublishStep;
use crate::relevance::Classification;
use crate::routing::{Agent, RankEntry, Readiness, TieBreak, Vendor};
use crate::station::{Condition, RiskClass, Role, Stage, Station, TakeOverBlocker};
use crate::verdict::Round;
use crate::worktree_location::WorktreeLocation;

/// The branch and commit an order starts from and is taken over into.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaseRef {
    /// `None` where the working copy was on no branch.
    #[serde(with = "empty_as_none")]
    pub branch: Option<BranchName>,
    /// Its commit when the order started, or when its target was last merged in; `None` in a repository without one.
    #[serde(with = "empty_as_none")]
    pub commit: Option<CommitHash>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OrderOptions {
    pub risk: RiskChoice,
    /// The path scope; empty for none.
    pub scope: Vec<String>,
    pub budget: Option<Budget>,
    /// Fixed entries per role.
    pub casting: std::collections::BTreeMap<Role, RankEntry>,
    pub skip_spec_approval: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<Box<crate::issue_origin::IssueOrigin>>,
    /// A scout's proposal of a rule change: the scout writes the specification, which waits at G1 in every stage.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rule_proposal: bool,
    /// With or without the planner.
    #[serde(default, skip_serializing_if = "crate::choices::Flow::is_planned")]
    pub flow: crate::choices::Flow,
    /// The files the order brings along, frozen with their hash.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<crate::choices::Attachment>,
    /// The split it is a sub-order of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<Box<crate::split::PartOf>>,
    /// The automation that asked for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automation: Option<String>,
    /// The connected services its agent reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub services: Option<Box<crate::services::OrderServices>>,
    /// The other server it came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elsewhere: Option<Box<crate::choices::Elsewhere>>,
}

impl OrderOptions {
    /// The split the order is a sub-order of, with its parent and the sub-orders it waits for.
    pub fn part(&self) -> Option<&crate::split::PartOf> {
        self.part.as_deref()
    }
}

/// Why a station or step was skipped, as the log says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipWhy {
    /// In stage 1 the user's text is the specification.
    UserWroteSpec,
    /// G1 was skipped for class low, as the project allows.
    SpecApprovalSkipped,
    /// The order has no path scope, so the path scope gate does not run.
    NoPathScope,
    /// No reviewer agent in stage 1.
    NoReviewerInStageOne,
    /// A maintainer released the text of the issue the order carries out.
    IssueReleased,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptKind {
    /// The planner's specification.
    Plan,
    /// The builder's first turn.
    Build,
    /// Back to the builder with findings or a comment.
    Rework,
    /// Going on after a pause, a retry or a restart.
    Resume,
    /// Another entry takes over the station, with a summary.
    Handoff,
    /// The reviewer's verdict.
    Review,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "outcome", content = "detail")]
pub enum TurnOutcome {
    /// It succeeded; only this leads to the gate.
    Succeeded,
    /// It failed, with the agent's words.
    Failed(String),
    Cancelled,
    ConnectionLost,
}

/// A side effect with an operation id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "action")]
pub enum Action {
    /// Create the worktree and branch, copy files, run the setup command.
    PrepareWorktree {
        branch: BranchName,
        /// The commit it starts at.
        base: CommitHash,
        location: WorktreeLocation,
    },
    /// Commit the worktree's changes after a turn.
    Commit {
        branch: BranchName,
        /// Its head before.
        parent: CommitHash,
    },
    /// Merge the target branch into the order's branch.
    MergeTarget {
        /// The order's branch.
        branch: BranchName,
        /// Its head before.
        head: CommitHash,
        target: BranchName,
    },
    /// Reverse the hunks the user rejected at G2 in the worktree, which is clean at `head` before.
    RejectHunks {
        /// The branch's head the worktree is at.
        head: CommitHash,
        hunks: Vec<HunkId>,
    },
    /// Take the order's branch over into the target branch.
    TakeOver {
        target: BranchName,
        /// The commit taken over.
        head: CommitHash,
        /// The target's head the take-over expects.
        expected: CommitHash,
    },
    RemoveCheckpoints {
        /// The checkpoint threads.
        threads: Vec<CheckpointThreadName>,
    },
    /// Remove the worktree and its build folder.
    RemoveWorktree {
        path: WorktreePath,
        /// The branch, which is deleted once taken over or aborted.
        branch: BranchName,
    },
    /// Push the order's accepted commit as its branch to the service, with the user's credentials.
    Push {
        /// The branch on the service.
        branch: BranchName,
        /// The commit G2 accepted.
        commit: CommitHash,
    },
    /// Open a merge request of the branch into its base, or take the one there is.
    OpenChange {
        /// The order's branch.
        branch: BranchName,
        /// The branch it goes into.
        base: BranchName,
        /// The marker in its text ([`crate::publish::marker`]).
        marker: Marker,
    },
    CommentIssue {
        issue: u64,
        /// The marker in the comment.
        marker: Marker,
    },
}

impl Action {
    /// The step of publishing it is, which writes to GitHub or GitLab after G2 on the user's click.
    pub fn publish_step(&self) -> Option<PublishStep> {
        match self {
            Action::Push { .. } => Some(PublishStep::Push),
            Action::OpenChange { .. } => Some(PublishStep::Change),
            Action::CommentIssue { .. } => Some(PublishStep::Comment),
            Action::PrepareWorktree { .. }
            | Action::Commit { .. }
            | Action::MergeTarget { .. }
            | Action::RejectHunks { .. }
            | Action::TakeOver { .. }
            | Action::RemoveCheckpoints { .. }
            | Action::RemoveWorktree { .. } => None,
        }
    }

    /// Whether it removes what a finished or aborted order left behind.
    pub fn cleans(&self) -> bool {
        matches!(self, Action::RemoveCheckpoints { .. } | Action::RemoveWorktree { .. })
    }

    /// The state a restart checks before it repeats the action, so nothing happens twice.
    pub fn target(&self, op: &OperationId) -> TargetState {
        match self {
            Action::PrepareWorktree { branch, .. } => TargetState::WorktreeReady { branch: branch.clone() },
            Action::RejectHunks { head, hunks } => TargetState::HunksReversed {
                head: head.clone(),
                hunks: hunks.clone(),
            },
            Action::Commit { branch, parent } => TargetState::CommitWithTrailer {
                branch: branch.clone(),
                parent: parent.clone(),
                operation: op.clone(),
            },
            Action::MergeTarget { branch, target, .. } => TargetState::BranchContains {
                branch: branch.clone(),
                other: target.clone().into(),
            },
            Action::TakeOver { target, head, .. } => TargetState::BranchContains {
                branch: target.clone(),
                other: head.clone().into(),
            },
            Action::RemoveCheckpoints { threads } => TargetState::CheckpointsGone {
                threads: threads.clone(),
            },
            Action::RemoveWorktree { path, .. } => TargetState::WorktreeGone { path: path.clone() },
            Action::Push { branch, commit } => TargetState::RemoteBranchAt {
                branch: branch.clone(),
                commit: commit.clone(),
            },
            Action::OpenChange { branch, marker, .. } => TargetState::ChangeFor {
                branch: branch.clone(),
                marker: marker.clone(),
            },
            Action::CommentIssue { issue, marker } => TargetState::IssueComment {
                issue: *issue,
                marker: marker.clone(),
            },
        }
    }

    pub fn pre(&self) -> PreState {
        match self {
            Action::PrepareWorktree { base, .. } => PreState::Commit(base.clone()),
            Action::Commit { parent, .. } => PreState::Head(parent.clone()),
            Action::MergeTarget { head, .. } | Action::RejectHunks { head, .. } => PreState::Head(head.clone()),
            Action::TakeOver { expected, .. } => PreState::Head(expected.clone()),
            Action::Push { commit, .. } => PreState::Commit(commit.clone()),
            Action::RemoveCheckpoints { .. }
            | Action::RemoveWorktree { .. }
            | Action::OpenChange { .. }
            | Action::CommentIssue { .. } => PreState::Nothing,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "pre", content = "commit")]
pub enum PreState {
    /// This commit exists.
    Commit(CommitHash),
    /// The branch's head is this commit.
    Head(CommitHash),
    Nothing,
}

/// A state the app can check to tell whether an action happened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "target")]
pub enum TargetState {
    /// A worktree is checked out on this branch and its preparation finished: files copied, setup command run. The app
    /// marks a worktree once it is prepared; one without the mark is removed, so it is prepared again.
    #[serde(alias = "worktree_on")]
    WorktreeReady {
        branch: BranchName,
    },
    /// The order's worktree is at `head` with the hunks reversed, not yet committed.
    HunksReversed {
        head: CommitHash,
        hunks: Vec<HunkId>,
    },
    /// The branch has a commit on `parent` whose trailer names the operation.
    CommitWithTrailer {
        branch: BranchName,
        /// The commit's parent.
        parent: CommitHash,
        /// The operation in its trailer ([`crate::OPERATION_TRAILER`]).
        operation: OperationId,
    },
    /// The branch contains `other`, a branch or commit.
    BranchContains {
        branch: BranchName,
        /// What it contains.
        other: Revision,
    },
    CheckpointsGone {
        threads: Vec<CheckpointThreadName>,
    },
    WorktreeGone {
        path: WorktreePath,
    },
    RemoteBranchAt {
        branch: BranchName,
        commit: CommitHash,
    },
    /// The service has a merge request of the branch, in any state, with the marker in its text.
    ChangeFor {
        branch: BranchName,
        marker: Marker,
    },
    IssueComment {
        issue: u64,
        marker: Marker,
    },
}

impl TargetState {
    /// Whether only GitHub or GitLab can tell, not the local repository.
    pub fn on_service(&self) -> bool {
        matches!(
            self,
            TargetState::RemoteBranchAt { .. } | TargetState::ChangeFor { .. } | TargetState::IssueComment { .. }
        )
    }
}

/// What an action achieved, as the app reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "result")]
pub enum OpResult {
    /// The worktree is ready; with the setup command's outcome when there was one.
    Prepared {
        path: WorktreePath,
        /// The tree of the base commit.
        tree: TreeHash,
        setup: Option<crate::gates::CommandOutcome>,
        /// The files copied, with their hashes, for the manifest.
        copied: Vec<crate::evidence::ManifestEntry>,
    },
    Committed {
        commit: CommitHash,
        tree: TreeHash,
        /// The commit the worktree was made at, where that is not the base the order froze; it becomes the order's base.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base: Option<CommitHash>,
    },
    NothingToCommit,
    /// The rejected hunks are reversed in the worktree.
    Reversed,
    /// The target was merged in, or there was nothing to merge.
    Merged {
        /// The order's head after.
        head: CommitHash,
        tree: TreeHash,
        /// The target's commit merged in, the order's new base.
        base: CommitHash,
        /// Whether the target had moved, so a merge commit was made.
        moved: bool,
    },
    /// Merging the target conflicted; nothing was changed.
    Conflict {
        paths: Vec<String>,
    },
    /// The order is in the target branch.
    TakenOver {
        /// The target's head after.
        commit: CommitHash,
    },
    /// The take-over cannot go ahead now.
    Blocked {
        blocker: TakeOverBlocker,
    },
    /// The target branch moved since the merge; it is merged in again.
    TargetMoved,
    Removed,
    /// The branch is on the service at the accepted commit.
    Pushed,
    /// The merge request was opened, or found.
    ChangeOpened {
        change: crate::publish::ChangeRef,
    },
    /// The issue has the comment, made now or found.
    Commented {
        /// The comment's page.
        url: String,
    },
    Failed {
        #[serde(flatten)]
        fault: crate::fault::Fault,
    },
}

/// One change of an order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "event")]
pub enum Event {
    Created {
        title: String,
        goal: String,
        criteria: Vec<Criterion>,
        options: OrderOptions,
        /// Where it starts.
        base: BaseRef,
        /// The stage the app ran in.
        stage: Stage,
    },
    OptionChanged {
        change: OptionChange,
    },
    CriteriaChanged {
        criteria: Vec<Criterion>,
    },
    Entered {
        station: Station,
    },
    Skipped {
        station: Station,
        why: SkipWhy,
    },
    Condition {
        condition: Condition,
    },
    /// The factory now waits for this.
    Phase {
        phase: Phase,
    },
    /// A side effect begins.
    Begun {
        op: OperationId,
        action: Action,
        pre: PreState,
        /// The state that shows it happened.
        target: TargetState,
    },
    Finished {
        op: OperationId,
        /// What it achieved.
        result: OpResult,
    },
    /// A side effect did not happen: a restart found its target state missing.
    Dropped {
        op: OperationId,
    },
    /// The agent configuration was frozen outside the builder's reach.
    Frozen {
        /// Where it lies.
        dir: FrozenDir,
    },
    SessionStarted {
        role: Role,
        /// The entry of the ranked list.
        entry: RankEntry,
        /// Its place in the list.
        index: usize,
        vendor: Vendor,
        /// The app's id of the session.
        session: SessionKey,
        /// What resumes it after its process ended.
        resume: Option<ResumeId>,
        /// Its quota was unknown when routing chose it.
        quota_unknown: bool,
        /// The reviewer is of a builder's vendor.
        same_vendor: bool,
        /// The entry routing's tie-break passed over for this one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tie_break: Option<TieBreak>,
        /// It goes on with the role's earlier thread, whose usage reports count from that thread's start.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        resumed: bool,
    },
    /// A session could not start; routing passes to the next entry.
    SessionFailed {
        role: Role,
        /// The entry's place.
        index: usize,
        readiness: Readiness,
    },
    SessionEnded {
        role: Role,
    },
    Prompted {
        prompt: PromptId,
        role: Role,
        kind: PromptKind,
        /// Its findings stay open until the answer is taken, so a turn that fails asks with them again.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        open: bool,
    },
    TurnEnded {
        prompt: PromptId,
        outcome: TurnOutcome,
    },
    /// The factory stopped a turn.
    TurnStopped {
        prompt: PromptId,
        /// Why, when a limit stopped it; `None` when the user or a pause did.
        why: Option<Overdue>,
    },
    /// Background work still running after the turn was stopped before the gate.
    LeftoversStopped {
        /// How many entries.
        background: u32,
    },
    Retry {
        /// The attempt it will be, counted from one.
        attempt: u32,
        /// Whether the failure counted as an attempt; not within the grace after waking.
        counted: bool,
        delay_ms: u64,
    },
    /// A role's session used this much since the last report.
    Spent {
        role: Role,
        service: Option<String>,
        spend: Spend,
        /// The path had no reliable figure.
        unmetered: bool,
        /// The session's report the spending was counted up to, against which the next report of the role's thread
        /// counts, also after a restart.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total: Option<UsageReport>,
    },
    Classified {
        /// What changed that matters.
        classification: Classification,
    },
    /// The user let a classification, a ref change or a late G1 pass.
    Acknowledged,
    /// A step of the review row ran.
    Gate {
        record: GateRecord,
    },
    Reviewed {
        round: Round,
    },
    /// The review row failed and the order goes back to the builder with this.
    Findings {
        /// What the builder gets.
        text: String,
        /// Whether it counts as a review round.
        round: bool,
    },
    Sealed {
        evidence: Box<Evidence>,
    },
    Invalidated {
        why: Invalidation,
    },
    /// A deviation for the evidence.
    Deviated {
        deviation: Deviation,
    },
    /// The planner's specification.
    Specified {
        markdown: String,
        /// The risk class it proposes.
        risk: Option<RiskClass>,
    },
    /// G1: the user approved the specification.
    Approved,
    /// The user commented the specification or sent the order back to the builder.
    Commented {
        role: Role,
        text: String,
    },
    /// The user opened the diff, which G2 needs at class high.
    DiffOpened,
    /// G2: the user accepted, rejecting these hunks.
    Accepted {
        /// The fingerprint accepted.
        fingerprint: Fingerprint,
        rejected: Vec<HunkId>,
    },
    /// G2 stands after the base moved without changing the diff.
    AcceptanceKept,
    /// The user keeps the order's branch instead of taking it over.
    BranchKept {
        /// The choice is void, since the partial acceptance it was made with failed.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        dropped: bool,
    },
    /// The user asked for the order to go to GitHub or GitLab with these texts, or to try again.
    PublishRequested {
        /// The texts, without the marker.
        texts: crate::publish::Outgoing,
    },
    /// Publishing stopped; nothing more goes out until the user tries again.
    PublishFailed {
        failure: crate::publish::PublishFailure,
    },
    /// The user took the station over by hand.
    ByHand,
    /// The user handed the station back to the Leitstand.
    BackToLeitstand,
    /// The user wrote into a session.
    Intervened {
        role: Role,
    },
    /// The user switched a session's model.
    ModelSwitched {
        role: Role,
        model: String,
        vendor: Vendor,
    },
    /// Another entry took over a station.
    AgentSwitched {
        role: Role,
        from: Agent,
        /// The entry before, which this station run does not use again.
        index: usize,
        /// Whether its quota ran out, as opposed to a failure.
        quota: bool,
    },
    /// A session waits on the user.
    Asked {
        request: RequestId,
    },
    Answered {
        request: RequestId,
    },
    /// The builder confirmed the criteria, objected to them, or said neither, in a turn that asked for its word.
    CriteriaReplied {
        /// What it said.
        reply: crate::contract::CriteriaReply,
    },
    /// The user overruled the builder's objection: the criteria stand as they are.
    ObjectionOverruled,
    /// Its agent read over a connection.
    ServiceRead {
        read: crate::services::ServiceRead,
    },
    /// The order's issue reads differently from what the order froze; it is taken over only on the user's word.
    IssueChanged {
        /// The issue's description as it reads now.
        body: String,
    },
    /// The user took the issue's change over: the order's origin, and its goal, are the issue's new text.
    IssueTaken {
        /// The issue as it reads now, frozen with its hash.
        origin: crate::issue_origin::IssueOrigin,
    },
    /// The base was merged in and is now this commit.
    Rebased {
        /// The new base commit.
        base: CommitHash,
    },
    /// The worktree gained a commit made by the factory or the merge.
    Head {
        commit: CommitHash,
        tree: TreeHash,
    },
    /// The planner asked the user before writing the specification.
    Clarifying {
        questions: Vec<String>,
    },
    /// The user answered the planner's questions, one answer per question; none when the user let them pass.
    Clarified {
        answers: Vec<String>,
    },
    /// The planner proposed a split instead of a specification.
    SplitProposed {
        parts: Vec<crate::split::Part>,
    },
    /// The planner's split or questions could not stand; the planner gets the reason.
    SplitRefused {
        problem: crate::split::SplitProblem,
    },
    /// G1 approved the split as edited: the order has no worktree from now on, and its sub-orders are these orders.
    SplitApproved {
        /// The sub-orders as approved.
        parts: Vec<crate::split::Part>,
        /// Their orders, in the same order.
        children: Vec<crate::ids::OrderId>,
    },
    /// The user let a sub-order start without the predecessor that stopped.
    DependencyDropped {
        /// The predecessor.
        order: crate::ids::OrderId,
    },
}

/// What the factory waits for while an order runs.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "phase")]
pub enum Phase {
    /// Nothing; the next step is decided from the station.
    #[default]
    Idle,
    /// A free slot.
    Slot,
    /// The take-over of the sub-orders a sub-order builds on.
    Predecessors,
    /// The sub-orders of an order that was split.
    Parts,
    /// The worktree.
    Preparing {
        op: OperationId,
    },
    /// The frozen agent configuration.
    Freezing,
    /// A session of `role`, from the entry at `index`.
    Starting {
        role: Role,
        /// The entry.
        index: usize,
    },
    Turn {
        prompt: PromptId,
    },
    /// A retry's wait.
    Retrying,
    /// The secrets scan of a turn's changes before the commit.
    TurnScan,
    /// The commit after a turn.
    Committing {
        op: OperationId,
    },
    /// The ref watch after a turn.
    Refs,
    /// The diff's paths.
    Diffing,
    /// The secrets scan of the diff.
    Scanning,
    Gate {
        index: usize,
    },
    /// The reviewer's input: diff and commit messages.
    ReviewInput,
    /// Hunks rejected at G2.
    Rejecting,
    /// The manifest of inputs outside the tree, for sealing or checking the evidence.
    Manifest,
    /// The take-over queue of the target branch.
    Queue,
    Merging {
        op: OperationId,
    },
    /// Comparing the diff against the old and the new base.
    Comparing,
    TakingOver {
        op: OperationId,
    },
    /// Removing checkpoints and the worktree.
    Cleaning {
        op: OperationId,
    },
    /// A restart checks whether an operation happened.
    Verifying {
        op: OperationId,
    },
    /// The secrets scan of the text that goes to GitHub or GitLab.
    PublishScan,
    /// A step of publishing: push, merge request or comment.
    Publishing {
        op: OperationId,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worktree_check_logged_under_its_old_name_still_reads() {
        let old = r#"{"target":"worktree_on","branch":"order/o1"}"#;
        let read: TargetState = serde_json::from_str(old).unwrap();
        assert_eq!(
            read,
            TargetState::WorktreeReady {
                branch: BranchName::new("order/o1")
            }
        );
    }
}
