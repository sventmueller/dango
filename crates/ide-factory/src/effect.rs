//! What the factory asks the app to do. Effects are plain data; the app carries them out on its lanes, after it wrote
//! the step's log entries, and reports back with an [`crate::Input`]. Effects that change the repository carry an
//! [`OperationId`] that their result names again (E167).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::budget::Spend;
use crate::event::{Action, TargetState};
use crate::ids::{HunkId, OperationId, OrderId, PromptId, RequestId, RunId, SessionKey};
use crate::routing::RankEntry;
use crate::station::Role;
use crate::workflow::{GateSandbox, TestService, WorktreeLocation};

/// A command run in the gate sandbox (E187) under its deadline and output limit (C67).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxRun {
    pub command: String,
    /// Extra environment variables over the allow list of an environment without credentials (E186).
    pub env: BTreeMap<String, String>,
    /// Hosts it may reach; empty for no network.
    pub network: Vec<String>,
    /// Unix sockets it may reach.
    pub sockets: Vec<String>,
    /// How tightly the gate sandbox holds it.
    #[serde(default)]
    pub sandbox: GateSandbox,
    /// The test services it gets (E492).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<TestService>,
    /// When the whole process group is ended.
    pub deadline_ms: u64,
    /// How much output it may print before it is ended.
    pub output_limit: u64,
}

/// What a secrets scan covers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "range")]
pub enum ScanRange {
    /// The worktree's uncommitted changes, before the factory commits them.
    Pending,
    /// The diff between two commits.
    Diff { base: String, head: String },
}

/// How the factory answers a request of a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "answer", content = "text")]
pub enum Answer {
    Text(String),
    /// Refused, with the reason the agent is told (E173, E189).
    Refuse(String),
}

/// What a notification is about (E175, I9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Notice {
    /// The order waits for the user.
    Waiting,
    /// A station failed.
    Failed,
    /// The evidence is ready for acceptance.
    ReadyForAcceptance,
    /// A budget is spent (C64).
    BudgetSpent,
    /// The order is taken over.
    Done,
}

/// One thing for the app to do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "effect")]
pub enum Effect {
    /// Create the order's worktree and branch at `base`, copy `copy` from the main checkout by `clonefile`, and run
    /// the setup command in the gate sandbox (E188). Answered by [`crate::InputKind::Done`].
    PrepareWorktree {
        order: OrderId,
        op: OperationId,
        branch: String,
        /// The commit to start at.
        base: String,
        location: WorktreeLocation,
        /// What to copy.
        copy: Vec<String>,
        setup: Option<SandboxRun>,
    },
    /// Freeze the effective agent and scanner configuration from the main checkout outside the builder's reach
    /// (E172). Answered by [`crate::InputKind::Frozen`].
    FreezeConfig {
        order: OrderId,
        /// The paths of the fixed group, as patterns.
        paths: Vec<String>,
    },
    /// Start or resume a session for a role (E165, E170, E173). Answered by [`crate::InputKind::SessionStarted`] or
    /// [`crate::InputKind::SessionFailed`].
    StartSession {
        order: OrderId,
        role: Role,
        /// The entry routing chose.
        entry: RankEntry,
        /// What resumes an earlier session of the role (A15).
        resume: Option<String>,
        worktree: String,
        /// The frozen configuration the path must load instead of the worktree's (E172).
        frozen: String,
        /// Whether the role may only read (E173).
        read_only: bool,
        /// Whether subagents and background work stay on; off where the path does not report them (E189).
        subagents: bool,
        /// Tools switched on for the role (E191).
        tools: Vec<String>,
        /// A ceiling in dollars for paths that take one at their start (C64).
        budget_usd: Option<f64>,
        /// The name of the checkpoint thread (F67).
        checkpoint_thread: String,
    },
    /// Send a prompt; the turn it starts ends with [`crate::SessionEvent::TurnEnded`] for `prompt`.
    SendPrompt {
        order: OrderId,
        session: SessionKey,
        prompt: PromptId,
        text: String,
        /// A JSON schema the answer must follow, where the path takes one (C63).
        schema: Option<String>,
    },
    /// Stop the running turn.
    StopTurn { order: OrderId, session: SessionKey },
    /// Stop background work still running after a turn (E189).
    StopBackground { order: OrderId, session: SessionKey },
    /// End a session's process (E189).
    EndSession { order: OrderId, session: SessionKey },
    /// Answer a request of a session.
    AnswerRequest {
        order: OrderId,
        session: SessionKey,
        request: RequestId,
        answer: Answer,
    },
    /// Remember the main repository's refs before a turn, for the ref watch (E173).
    SnapshotRefs { order: OrderId },
    /// Compare the main repository's refs with the snapshot. Answered by [`crate::InputKind::Refs`].
    CompareRefs { order: OrderId },
    /// Scan for secrets with the frozen gitleaks configuration (C52). Answered by [`crate::InputKind::Scanned`].
    ScanSecrets {
        order: OrderId,
        /// The run, which the result names.
        run_id: RunId,
        /// What to scan.
        range: ScanRange,
    },
    /// Commit the worktree's changes, without hooks (E192), with the operation in a trailer. Answered by
    /// [`crate::InputKind::Done`].
    Commit {
        order: OrderId,
        op: OperationId,
        message: String,
        /// The head it expects.
        parent: String,
    },
    /// List the paths the diff changes with their status. Answered by [`crate::InputKind::Diff`].
    DiffNames {
        order: OrderId,
        /// The run, which the result names.
        run_id: RunId,
        base: String,
        head: String,
    },
    /// Run a gate command in the worktree under the gate sandbox. Answered by [`crate::InputKind::GateDone`].
    RunGate {
        order: OrderId,
        /// The run, which the result names.
        run_id: RunId,
        index: usize,
        name: String,
        run: SandboxRun,
        /// A folder of its own outside the worktree for pictures (C69).
        images: Option<String>,
    },
    /// Stop a running gate and wait until the supervisor confirms its end (C67).
    StopGate { order: OrderId },
    /// Collect the reviewer's input: diff and commit messages (E179). Answered by [`crate::InputKind::ReviewInput`].
    CollectReviewInput { order: OrderId, base: String, head: String },
    /// Read the manifest of inputs outside the tree: the copied files' hashes and the state of path dependencies
    /// outside the repository (C69). Answered by [`crate::InputKind::Manifest`].
    ReadManifest {
        order: OrderId,
        /// The files copied into the worktree.
        copied: Vec<String>,
    },
    /// Reverse the hunks the user rejected at G2 in the worktree (C55). Answered by [`crate::InputKind::Done`].
    RejectHunks {
        order: OrderId,
        op: OperationId,
        hunks: Vec<HunkId>,
    },
    /// Merge the target branch into the order's branch; on conflict, change nothing. Answered by
    /// [`crate::InputKind::Done`].
    MergeTarget {
        order: OrderId,
        op: OperationId,
        target: String,
    },
    /// Tell whether the order's diff against the new base is byte for byte the one against the old (C56). Answered
    /// by [`crate::InputKind::Compared`].
    CompareDiffs {
        order: OrderId,
        /// The run, which the result names.
        run_id: RunId,
        old_base: String,
        /// The head before the merge.
        old_head: String,
        new_base: String,
        /// The head after the merge.
        new_head: String,
    },
    /// Take the order over into its target branch (E164), only if the working copy is on it and clean and its head
    /// is `expected`. Answered by [`crate::InputKind::Done`].
    TakeOver {
        order: OrderId,
        op: OperationId,
        target: String,
        /// The commit to take over.
        head: String,
        /// The target's expected head.
        expected: String,
    },
    /// Remove the order's checkpoints, before the worktree (C70). Answered by [`crate::InputKind::Done`].
    RemoveCheckpoints {
        order: OrderId,
        op: OperationId,
        threads: Vec<String>,
    },
    /// Remove the worktree, its build folder and the branch. Answered by [`crate::InputKind::Done`].
    RemoveWorktree {
        order: OrderId,
        op: OperationId,
        path: String,
        branch: String,
        /// Keep the branch, as after a take-over by hand.
        keep_branch: bool,
        /// The reports to keep in the project folder before the worktree goes; none for an aborted order.
        reports: Vec<String>,
    },
    /// Remove what the app keeps of the deleted `order`: its log, its specification, its frozen configuration, its runs
    /// and its kept reports.
    DeleteOrder { order: OrderId },
    /// Scan the text that is to go to GitHub or GitLab with the order's frozen gitleaks configuration (E177, I4).
    /// Answered by [`crate::InputKind::Scanned`].
    ScanOutgoing {
        order: OrderId,
        /// The run, which the result names.
        run_id: RunId,
        /// Everything that goes out, marker included.
        text: String,
    },
    /// Push `commit` as `branch` to the folder's service with the user's own git, credentials and hooks, from the
    /// main repository (E177, E186). Answered by [`crate::InputKind::Done`].
    Push {
        order: OrderId,
        op: OperationId,
        /// The branch on the service.
        branch: String,
        /// The commit G2 accepted.
        commit: String,
    },
    /// Open a merge request of `branch` into `base`, unless the service has one of the branch with the marker in
    /// its text already. Answered by [`crate::InputKind::Done`].
    OpenChange {
        order: OrderId,
        op: OperationId,
        /// The order's branch.
        branch: String,
        /// The branch it goes into.
        base: String,
        title: String,
        /// The Markdown body, marker included.
        body: String,
        /// The marker to look for.
        marker: String,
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
        marker: String,
    },
    /// After a restart: check whether an operation's target state holds (E167). Answered by
    /// [`crate::InputKind::Verified`].
    Verify {
        order: OrderId,
        op: OperationId,
        action: Action,
        /// The state to check.
        target: TargetState,
    },
    /// Write the specification into the order's folder (E178).
    WriteSpec { order: OrderId, markdown: String },
    /// Post a notification (I9); never during self-tests (R12).
    Notify { order: OrderId, notice: Notice },
    /// Hold or release the activity that keeps the Mac awake (E169).
    WakeLock {
        hold: bool,
        /// How many orders run, for the activity's reason.
        running: usize,
    },
    /// Add spending to the daily account across projects, which the app keeps (E168); not when the order's log
    /// could not be written, since the order counts the spending again with its next usage report.
    AddToDay {
        /// The order that spent it.
        order: OrderId,
        service: Option<String>,
        spend: Spend,
    },
    /// Read the daily account again; one that still cannot be read is set aside, and the day counts from zero.
    ReadDay { order: OrderId },
    /// Store a confirmation for this project on this Mac (E190).
    Confirm { hash: String },
}

impl Effect {
    /// The order the effect belongs to; the app skips it when that order's log could not be written.
    pub fn order(&self) -> Option<&OrderId> {
        match self {
            Effect::PrepareWorktree { order, .. }
            | Effect::FreezeConfig { order, .. }
            | Effect::StartSession { order, .. }
            | Effect::SendPrompt { order, .. }
            | Effect::StopTurn { order, .. }
            | Effect::StopBackground { order, .. }
            | Effect::EndSession { order, .. }
            | Effect::AnswerRequest { order, .. }
            | Effect::SnapshotRefs { order }
            | Effect::CompareRefs { order }
            | Effect::ScanSecrets { order, .. }
            | Effect::Commit { order, .. }
            | Effect::DiffNames { order, .. }
            | Effect::RunGate { order, .. }
            | Effect::StopGate { order }
            | Effect::CollectReviewInput { order, .. }
            | Effect::ReadManifest { order, .. }
            | Effect::RejectHunks { order, .. }
            | Effect::MergeTarget { order, .. }
            | Effect::CompareDiffs { order, .. }
            | Effect::TakeOver { order, .. }
            | Effect::RemoveCheckpoints { order, .. }
            | Effect::RemoveWorktree { order, .. }
            | Effect::DeleteOrder { order }
            | Effect::ScanOutgoing { order, .. }
            | Effect::Push { order, .. }
            | Effect::OpenChange { order, .. }
            | Effect::CommentIssue { order, .. }
            | Effect::Verify { order, .. }
            | Effect::WriteSpec { order, .. }
            | Effect::Notify { order, .. }
            | Effect::ReadDay { order }
            | Effect::AddToDay { order, .. } => Some(order),
            Effect::WakeLock { .. } | Effect::Confirm { .. } => None,
        }
    }
}
