//! What the factory asks the app to do. Effects are plain data; the app carries them out on its lanes, after it wrote
//! the step's log entries, and reports back with an [`crate::Input`]. Effects that change the repository carry an
//! [`OperationId`] that their result names again (E167). They come in groups the app carries out together, so each group
//! is matched without a catch-all and an effect nobody carries out does not compile.

use serde::{Deserialize, Serialize};

use crate::budget::Spend;
use crate::event::{Action, TargetState};
use crate::ids::{
    BranchName, CheckpointThreadName, CommitHash, ConfirmationHash, FrozenDir, HunkId, Marker, OperationId, OrderId,
    PromptId, RequestId, ResumeId, RunId, SessionKey, StartId, WorktreePath,
};
use crate::routing::RankEntry;
use crate::station::Role;
use crate::workflow::WorktreeLocation;

pub use crate::workflow::rules::SandboxRun;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "range")]
pub enum ScanRange {
    /// The worktree's changes since `head`, the last commit the factory knows, before it commits them.
    Pending {
        head: CommitHash,
    },
    Diff {
        base: CommitHash,
        head: CommitHash,
    },
}

/// How the factory answers a request of a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "answer", content = "text")]
pub enum Answer {
    Text(String),
    /// Refused, with the reason the agent is told.
    Refuse(String),
}

/// What a notification is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Notice {
    /// The order waits for the user.
    Waiting,
    Failed,
    /// The evidence is ready for acceptance.
    ReadyForAcceptance,
    BudgetSpent,
    /// The order is taken over.
    Done,
}

/// One thing for the app to do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Effect {
    Session(SessionEffect),
    Check(CheckEffect),
    Operation(OperationEffect),
    Publish(PublishEffect),
    App(AppEffect),
}

/// What an order asks of its sessions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "effect")]
pub enum SessionEffect {
    /// Start or resume a session for a role. Answered by [`crate::InputKind::SessionStarted`] or
    /// [`crate::InputKind::SessionFailed`].
    StartSession {
        order: OrderId,
        /// The start, which the answer names.
        start: StartId,
        role: Role,
        /// The entry routing chose.
        entry: RankEntry,
        /// What resumes an earlier session of the role.
        resume: Option<ResumeId>,
        worktree: WorktreePath,
        /// The frozen configuration the path must load instead of the worktree's.
        frozen: FrozenDir,
        read_only: bool,
        /// Whether subagents and background work stay on; off where the path does not report them.
        subagents: bool,
        tools: Vec<String>,
        /// A ceiling in dollars for paths that take one at their start.
        budget_usd: Option<f64>,
        /// The name of the checkpoint thread.
        checkpoint_thread: CheckpointThreadName,
    },
    /// Send a prompt; the turn it starts ends with [`crate::SessionEvent::TurnEnded`] for `prompt`.
    SendPrompt {
        order: OrderId,
        session: SessionKey,
        prompt: PromptId,
        text: String,
        /// A JSON schema the answer must follow, where the path takes one.
        schema: Option<String>,
    },
    StopTurn {
        order: OrderId,
        session: SessionKey,
    },
    /// Stop background work still running after a turn.
    StopBackground {
        order: OrderId,
        session: SessionKey,
    },
    /// End a session's process.
    EndSession {
        order: OrderId,
        session: SessionKey,
    },
    AnswerRequest {
        order: OrderId,
        session: SessionKey,
        request: RequestId,
        answer: Answer,
    },
}

/// What an order wants to know of its worktree, its repository or its commands, which changes neither.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "effect")]
pub enum CheckEffect {
    /// Freeze the effective agent and scanner configuration from the main checkout outside the builder's reach.
    /// Answered by [`crate::InputKind::Frozen`].
    FreezeConfig {
        order: OrderId,
        /// The paths of the fixed group, as patterns.
        paths: Vec<String>,
    },
    /// Remember the main repository's refs before a turn, for the ref watch.
    SnapshotRefs { order: OrderId },
    /// Compare the main repository's refs with the snapshot. Answered by [`crate::InputKind::Refs`].
    CompareRefs { order: OrderId },
    /// Scan for secrets with the frozen gitleaks configuration. Answered by [`crate::InputKind::Scanned`].
    ScanSecrets {
        order: OrderId,
        /// The run, which the result names.
        run_id: RunId,
        range: ScanRange,
        worktree: WorktreePath,
        frozen: FrozenDir,
    },
    /// List the paths the diff changes with their status. Answered by [`crate::InputKind::Diff`].
    DiffNames {
        order: OrderId,
        /// The run, which the result names.
        run_id: RunId,
        base: CommitHash,
        head: CommitHash,
    },
    /// Run a gate command in the worktree under the gate sandbox. Answered by [`crate::InputKind::GateDone`].
    RunGate {
        order: OrderId,
        /// The run, which the result names.
        run_id: RunId,
        index: usize,
        name: String,
        run: SandboxRun,
        /// A folder of its own outside the worktree for pictures.
        images: Option<String>,
        worktree: WorktreePath,
        frozen: FrozenDir,
    },
    /// Stop a running gate and wait until the supervisor confirms its end.
    StopGate { order: OrderId },
    /// Collect the reviewer's input: diff and commit messages. Answered by [`crate::InputKind::ReviewInput`].
    CollectReviewInput {
        order: OrderId,
        base: CommitHash,
        head: CommitHash,
        worktree: WorktreePath,
    },
    /// Read the manifest of inputs outside the tree: the copied files' hashes and the state of path dependencies
    /// outside the repository. Answered by [`crate::InputKind::Manifest`].
    ReadManifest { order: OrderId, copied: Vec<String> },
    /// Tell whether the order's diff against the new base is byte for byte the one against the old. Answered by
    /// [`crate::InputKind::Compared`].
    CompareDiffs {
        order: OrderId,
        /// The run, which the result names.
        run_id: RunId,
        old_base: CommitHash,
        /// The head before the merge.
        old_head: CommitHash,
        new_base: CommitHash,
        /// The head after the merge.
        new_head: CommitHash,
    },
}

/// What changes the order's worktree or the repository, as an operation a restart verifies.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "effect")]
pub enum OperationEffect {
    /// Create the order's worktree and branch at `base`, copy `copy` from the main checkout by `clonefile`, and run
    /// the setup command in the gate sandbox. Answered by [`crate::InputKind::Done`].
    PrepareWorktree {
        order: OrderId,
        op: OperationId,
        branch: BranchName,
        /// The commit to start at.
        base: CommitHash,
        /// The branch that commit is the tip of, which the order is taken over into.
        target: BranchName,
        location: WorktreeLocation,
        copy: Vec<String>,
        setup: Option<SandboxRun>,
    },
    /// Commit the worktree's changes, without hooks, with the operation in a trailer. Answered by
    /// [`crate::InputKind::Done`].
    Commit {
        order: OrderId,
        op: OperationId,
        message: String,
        /// The head it expects.
        parent: CommitHash,
        worktree: WorktreePath,
    },
    /// Reverse the hunks the user rejected at G2 in the worktree. Answered by [`crate::InputKind::Done`].
    RejectHunks {
        order: OrderId,
        op: OperationId,
        hunks: Vec<HunkId>,
        /// The commit the diff with the hunks begins at.
        base: CommitHash,
        worktree: WorktreePath,
    },
    /// Merge the target branch into the order's branch; on conflict, change nothing. Answered by
    /// [`crate::InputKind::Done`].
    MergeTarget {
        order: OrderId,
        op: OperationId,
        target: BranchName,
    },
    /// Take the order over into its target branch, only if the working copy is on it and clean and its head is
    /// `expected`. Answered by [`crate::InputKind::Done`].
    TakeOver {
        order: OrderId,
        op: OperationId,
        target: BranchName,
        /// The commit to take over.
        head: CommitHash,
        /// The target's expected head.
        expected: CommitHash,
    },
    /// Remove the order's checkpoints, before the worktree. Answered by [`crate::InputKind::Done`].
    RemoveCheckpoints {
        order: OrderId,
        op: OperationId,
        threads: Vec<CheckpointThreadName>,
    },
    /// Remove the worktree, its build folder and the branch. Answered by [`crate::InputKind::Done`].
    RemoveWorktree {
        order: OrderId,
        op: OperationId,
        path: WorktreePath,
        branch: BranchName,
        /// Keep the branch, as after a take-over by hand.
        keep_branch: bool,
        /// The reports to keep in the project folder before the worktree goes; none for an aborted order.
        reports: Vec<String>,
    },
    /// After a restart: check whether an operation's target state holds. Answered by [`crate::InputKind::Verified`].
    Verify {
        order: OrderId,
        op: OperationId,
        action: Action,
        target: TargetState,
    },
}

/// The steps that bring an accepted order to GitHub or GitLab.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "effect")]
pub enum PublishEffect {
    /// Scan the text that is to go to GitHub or GitLab with the order's frozen gitleaks configuration. Answered by
    /// [`crate::InputKind::Scanned`].
    ScanOutgoing {
        order: OrderId,
        /// The run, which the result names.
        run_id: RunId,
        /// Everything that goes out, marker included.
        text: String,
        frozen: FrozenDir,
    },
    /// Push `commit` as `branch` to the folder's service with the user's own git, credentials and hooks, from the
    /// main repository. Answered by [`crate::InputKind::Done`].
    Push {
        order: OrderId,
        op: OperationId,
        /// The branch on the service.
        branch: BranchName,
        /// The commit G2 accepted.
        commit: CommitHash,
    },
    /// Open a merge request of `branch` into `base`, unless the service has one of the branch with the marker in
    /// its text already. Answered by [`crate::InputKind::Done`].
    OpenChange {
        order: OrderId,
        op: OperationId,
        /// The order's branch.
        branch: BranchName,
        /// The branch it goes into.
        base: BranchName,
        title: String,
        /// The Markdown body, marker included.
        body: String,
        /// The marker to look for.
        marker: Marker,
    },
    /// Comment on the issue, unless it has a comment with the marker already. Answered by
    /// [`crate::InputKind::Done`].
    CommentIssue {
        order: OrderId,
        op: OperationId,
        issue: u64,
        /// The comment, marker included.
        body: String,
        /// The marker to look for.
        marker: Marker,
    },
}

/// What the app keeps or shows for the orders.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "effect")]
pub enum AppEffect {
    /// Remove what the app keeps of the deleted `order`: its log, its specification, its frozen configuration, its runs
    /// and its kept reports.
    DeleteOrder { order: OrderId },
    /// Write the specification into the order's folder.
    WriteSpec { order: OrderId, markdown: String },
    /// Post a notification; never during self-tests.
    Notify { order: OrderId, notice: Notice },
    /// Hold or release the activity that keeps the Mac awake.
    WakeLock {
        hold: bool,
        /// How many orders run, for the activity's reason.
        running: usize,
    },
    /// Add spending to the daily account across projects, which the app keeps; not when the order's log could not be
    /// written, since the order counts the spending again with its next usage report.
    AddToDay {
        order: OrderId,
        service: Option<String>,
        spend: Spend,
    },
    /// Read the daily account again; one that still cannot be read is set aside, and the day counts from zero.
    ReadDay { order: OrderId },
    /// Store a confirmation for this project on this Mac.
    Confirm { hash: ConfirmationHash },
}

impl From<SessionEffect> for Effect {
    fn from(effect: SessionEffect) -> Effect {
        Effect::Session(effect)
    }
}

impl From<CheckEffect> for Effect {
    fn from(effect: CheckEffect) -> Effect {
        Effect::Check(effect)
    }
}

impl From<OperationEffect> for Effect {
    fn from(effect: OperationEffect) -> Effect {
        Effect::Operation(effect)
    }
}

impl From<PublishEffect> for Effect {
    fn from(effect: PublishEffect) -> Effect {
        Effect::Publish(effect)
    }
}

impl From<AppEffect> for Effect {
    fn from(effect: AppEffect) -> Effect {
        Effect::App(effect)
    }
}

impl Effect {
    /// The order the effect belongs to; the app skips it when that order's log could not be written.
    pub fn order(&self) -> Option<&OrderId> {
        match self {
            Effect::Session(effect) => Some(effect.order()),
            Effect::Check(effect) => Some(effect.order()),
            Effect::Operation(effect) => Some(effect.order()),
            Effect::Publish(effect) => Some(effect.order()),
            Effect::App(effect) => effect.order(),
        }
    }
}

impl SessionEffect {
    fn order(&self) -> &OrderId {
        match self {
            SessionEffect::StartSession { order, .. }
            | SessionEffect::SendPrompt { order, .. }
            | SessionEffect::StopTurn { order, .. }
            | SessionEffect::StopBackground { order, .. }
            | SessionEffect::EndSession { order, .. }
            | SessionEffect::AnswerRequest { order, .. } => order,
        }
    }
}

impl CheckEffect {
    fn order(&self) -> &OrderId {
        match self {
            CheckEffect::FreezeConfig { order, .. }
            | CheckEffect::SnapshotRefs { order }
            | CheckEffect::CompareRefs { order }
            | CheckEffect::ScanSecrets { order, .. }
            | CheckEffect::DiffNames { order, .. }
            | CheckEffect::RunGate { order, .. }
            | CheckEffect::StopGate { order }
            | CheckEffect::CollectReviewInput { order, .. }
            | CheckEffect::ReadManifest { order, .. }
            | CheckEffect::CompareDiffs { order, .. } => order,
        }
    }
}

impl OperationEffect {
    fn order(&self) -> &OrderId {
        match self {
            OperationEffect::PrepareWorktree { order, .. }
            | OperationEffect::Commit { order, .. }
            | OperationEffect::RejectHunks { order, .. }
            | OperationEffect::MergeTarget { order, .. }
            | OperationEffect::TakeOver { order, .. }
            | OperationEffect::RemoveCheckpoints { order, .. }
            | OperationEffect::RemoveWorktree { order, .. }
            | OperationEffect::Verify { order, .. } => order,
        }
    }
}

impl PublishEffect {
    fn order(&self) -> &OrderId {
        match self {
            PublishEffect::ScanOutgoing { order, .. }
            | PublishEffect::Push { order, .. }
            | PublishEffect::OpenChange { order, .. }
            | PublishEffect::CommentIssue { order, .. } => order,
        }
    }
}

impl AppEffect {
    fn order(&self) -> Option<&OrderId> {
        match self {
            AppEffect::DeleteOrder { order }
            | AppEffect::WriteSpec { order, .. }
            | AppEffect::Notify { order, .. }
            | AppEffect::AddToDay { order, .. }
            | AppEffect::ReadDay { order } => Some(order),
            AppEffect::WakeLock { .. } | AppEffect::Confirm { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_effect_is_written_as_before_it_had_a_group() {
        let order = OrderId("o1".into());
        let cases = [
            (
                Effect::from(CheckEffect::DiffNames {
                    order: order.clone(),
                    run_id: RunId(3),
                    base: CommitHash::new("b"),
                    head: CommitHash::new("h"),
                }),
                r#"{"effect":"diff_names","order":"o1","run_id":3,"base":"b","head":"h"}"#,
            ),
            (
                Effect::from(OperationEffect::RemoveCheckpoints {
                    order: order.clone(),
                    op: OperationId("o1-1".into()),
                    threads: vec![order.checkpoint_thread(Role::Builder)],
                }),
                r#"{"effect":"remove_checkpoints","order":"o1","op":"o1-1","threads":["o1-builder"]}"#,
            ),
            (
                Effect::from(AppEffect::WakeLock { hold: true, running: 2 }),
                r#"{"effect":"wake_lock","hold":true,"running":2}"#,
            ),
        ];
        for (effect, text) in cases {
            assert_eq!(serde_json::to_string(&effect).unwrap(), text);
            assert_eq!(serde_json::from_str::<Effect>(text).unwrap(), effect);
        }
    }
}
