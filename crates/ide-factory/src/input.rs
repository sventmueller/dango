//! What the app hands the factory: user commands, session events mapped into the factory's own types, results of
//! effects, and the clock. Every input comes with a [`Stamp`].

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::budget::{DailyAccount, UsageReport};
use crate::checks::Cause;
use crate::event::{BaseRef, OpResult, TurnOutcome};
use crate::fault::Fault;
use crate::gates::{CommandOutcome, SecretScan};
use crate::ids::{HunkId, OperationId, OrderId, PromptId, RequestId, RunId, SessionKey};
use crate::log::LogFailure;
use crate::options::{NewOrder, OptionChange};
use crate::quota::QuotaObservation;
use crate::relevance::Change;
use crate::routing::{Agent, AgentStatus, Readiness};
use crate::station::Role;
use crate::time::{Millis, Stamp};
use crate::workflow::rules::Rules;

/// An input with the time it happened.
#[derive(Debug, Clone, PartialEq)]
pub struct Input {
    pub at: Stamp,
    pub kind: InputKind,
}

impl Input {
    pub fn new(at: Stamp, kind: InputKind) -> Input {
        Input { at, kind }
    }
}

/// What a session asks of the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestKind {
    /// A question in free text: the order waits for the user (E189).
    Question,
    /// A permission outside the order's bounds that the path asks about, as long as orders may not refuse one
    /// themselves (C72).
    OutsideBounds,
    /// A plan request, which the mode "Auftrag" refuses (E189).
    Plan,
}

/// An event of an order's session, as the app maps it from the session driver (E165).
#[derive(Debug, Clone, PartialEq)]
pub enum SessionEvent {
    /// Something happened; what the session shows now.
    Activity {
        /// The status is `Running`.
        running: bool,
        /// Since when the oldest running tool call runs.
        tool_since: Option<Millis>,
        /// Subagents that run.
        subagents: u32,
        /// Background entries that run.
        background: u32,
        /// Messages waiting in the driver's queue (E184).
        queued: u32,
    },
    /// The turn of `prompt` ended with its typed outcome (C60), with the agent's last message; `None` for a turn
    /// the user's own message started (E184).
    TurnEnded {
        prompt: Option<PromptId>,
        outcome: TurnOutcome,
        /// The agent's final message, for the planner and the reviewer.
        answer: Option<String>,
    },
    /// The session waits on a request.
    Request {
        request: RequestId,
        kind: RequestKind,
        /// What it asks.
        asked: crate::station::Asked,
    },
    /// A request was answered elsewhere, such as in the AI tab.
    Answered { request: RequestId },
    /// What the session used so far.
    Usage { report: UsageReport },
    /// The stream had a gap; `reconciled` says whether messages, requests and usage were reconciled (C62).
    Gap { reconciled: bool },
    /// The session's process ended.
    Exited,
    /// The user wrote into the session (E184).
    Intervened,
    /// The user switched the session's model (E184).
    ModelSwitched { model: String },
}

/// A ref of the main repository that changed during a turn (E173).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefChange {
    /// The ref, such as `refs/heads/main`.
    pub name: String,
    /// Its value before, `None` when it was made.
    pub before: Option<String>,
    /// Its value after, `None` when it was deleted.
    pub after: Option<String>,
    /// The app made the change itself: a commit of the user, another order, a checkpoint.
    pub by_dango: bool,
}

/// What the reviewer reads of the order's work.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReviewInput {
    pub diff: String,
    /// The messages of the order's commits.
    pub commits: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum InputKind {
    /// New order from the sheet (E185); `id` is the app's, unique in its data folder, `dirty` whether the working
    /// copy has uncommitted changes.
    NewOrder {
        id: OrderId,
        /// What the user asked for.
        order: NewOrder,
        /// The branch and commit it starts from.
        base: BaseRef,
        /// Whether the working copy had uncommitted changes.
        dirty: bool,
    },
    /// G1: approve the specification.
    Approve(OrderId),
    /// Comment the specification; the comment goes to the planner.
    CommentSpec(OrderId, String),
    /// The user opened the order's diff (R70).
    DiffOpened(OrderId),
    /// G2: accept the evidence with `fingerprint`, rejecting `rejected` hunks (C55).
    Accept {
        order: OrderId,
        /// The fingerprint the user saw.
        fingerprint: String,
        /// The hunks rejected.
        rejected: Vec<HunkId>,
    },
    /// G2 without the take-over: accept the evidence with `fingerprint` and keep the order's branch, removing its
    /// worktree, so the user can bring it in by a merge request of their own where the app may not publish it (E177).
    KeepBranch {
        order: OrderId,
        /// The fingerprint the user saw.
        fingerprint: String,
        /// The hunks rejected, as with [`InputKind::Accept`].
        rejected: Vec<HunkId>,
    },
    /// The user's click on "Als Merge Request" (E177): with `fingerprint`, G2 that keeps the branch like
    /// [`InputKind::KeepBranch`] and publishes once the worktree is gone; without, publishing an order that is done
    /// with its branch kept, or trying again where it stopped. Pushes the branch, opens a merge request with `texts`,
    /// and comments the order's issue, after the secrets scan of everything that goes out.
    Publish {
        order: OrderId,
        /// The fingerprint the user saw, for G2 in the same click.
        fingerprint: Option<String>,
        /// The hunks G2 rejects, as with [`InputKind::Accept`]; only with `fingerprint`.
        rejected: Vec<HunkId>,
        /// The texts in the user's words.
        texts: crate::publish::Outgoing,
    },
    /// Back to the builder with a comment.
    BackToBuilder(OrderId, String),
    /// Change the criteria, one per line (E184).
    ChangeCriteria(OrderId, String),
    /// Change an option (E185).
    ChangeOption(OrderId, OptionChange),
    /// Take the station over by hand (E184).
    ByHand(OrderId),
    /// Hand the station back to the Leitstand (E184).
    BackToLeitstand(OrderId),
    /// The user edited the order's worktree in its review while it waited for G2 (E368): a new state, committed and
    /// reviewed again.
    Edited(OrderId),
    Abort(OrderId),
    /// Delete the finished order: it leaves the factory, and its log, specification and kept reports go.
    Delete(OrderId),
    /// Resume one order, or all paused ones (E167).
    Resume(Option<OrderId>),
    /// Let a wait pass: a changed agent configuration, a ref change, a late G1, a cancelled turn, a failed station.
    Continue(OrderId),
    Answer {
        order: OrderId,
        request: RequestId,
        text: String,
    },
    /// Answer the planner's questions (E221), one answer per question in their order; fewer leave the rest open.
    AnswerQuestions {
        order: OrderId,
        answers: Vec<String>,
    },
    /// G1 for the planner's split (E222) with the user's edits, applied in turn; [`InputKind::Approve`] approves it as
    /// proposed. The parts become orders of their own.
    ApproveSplit {
        order: OrderId,
        edits: Vec<crate::split::SplitEdit>,
    },
    /// The user confirmed the gate command set of this hash (E190).
    ConfirmGates(String),
    /// Take the change of the order's issue over, as the user's word (E176).
    TakeIssueChange(OrderId),
    /// The order's issue, read again, has this description; never its comments (E176).
    IssueRead {
        order: OrderId,
        /// The issue's description as it reads now.
        body: String,
    },
    /// The rule set: user defaults, workflow file and confirmations merged (E190).
    Rules(Box<Rules>),
    /// What the app knows about each path (E58, E170).
    Agents(BTreeMap<Agent, AgentStatus>),
    /// A quota was observed (C65).
    Quota(QuotaObservation),
    /// The daily account across projects (E168), or why nobody knows what the day spent.
    Day(Result<DailyAccount, Cause>),
    /// The figures of the folder's order logs, for routing's tie-break (E170, E180).
    Metrics(Box<crate::metrics::Metrics>),
    /// An event of an order's session.
    Session(OrderId, SessionKey, SessionEvent),
    SessionStarted {
        order: OrderId,
        role: Role,
        session: SessionKey,
        /// What resumes it after its process ended.
        resume: Option<String>,
    },
    /// A session could not start: sign-in or start failure (E170).
    SessionFailed {
        order: OrderId,
        role: Role,
        readiness: Readiness,
    },
    Done {
        order: OrderId,
        op: OperationId,
        /// What it achieved.
        result: OpResult,
    },
    /// After a restart: whether an operation's target state holds, with what it achieved if so.
    Verified {
        order: OrderId,
        op: OperationId,
        /// What it achieved, when its target state holds.
        reached: Option<OpResult>,
    },
    /// The agent configuration is frozen at `dir`, or freezing failed.
    Frozen(OrderId, Result<String, Cause>),
    /// The result of the secrets scan of a run, or why it could not run.
    Scanned(OrderId, RunId, Result<SecretScan, Cause>),
    /// The ref watch's changes, or why they are unknown.
    Refs(OrderId, Result<Vec<RefChange>, Cause>),
    /// The diff's paths, listed by a run, or why they are unknown.
    Diff(OrderId, RunId, Result<Vec<Change>, Cause>),
    GateDone {
        order: OrderId,
        run_id: RunId,
        index: usize,
        /// How the command ended, or why it could not run.
        outcome: Result<CommandOutcome, Cause>,
    },
    /// The reviewer's input, or why it could not be read.
    ReviewInput(OrderId, Result<ReviewInput, Cause>),
    /// The manifest of inputs outside the tree (C69), or why it could not be read.
    Manifest(OrderId, Result<crate::evidence::Manifest, Cause>),
    /// Whether the diff against the new base is byte for byte the old one (C56), as a run compared them; a comparison
    /// that failed counts as different, so the user accepts again.
    Compared(OrderId, RunId, bool),
    /// The step's log could not be written for this order, so none of its effects ran (E167).
    LogFailed(LogFailure),
    /// The Mac goes to sleep (E168).
    Sleep,
    Wake,
    /// The Mac runs on battery, or not (E169).
    Battery(bool),
    /// The folder lost its last window, or got one again (E166).
    Windows(bool),
    /// The app quits: running orders pause with "app ended" before the supervisor stops their processes (E167).
    Quit,
    Tick,
}

impl InputKind {
    /// Why the work it answers for has no result; `None` where it has one or answers for none.
    pub fn fault(&self) -> Option<Fault> {
        let cause = match self {
            InputKind::Done {
                result: OpResult::Failed { fault },
                ..
            } => return Some(fault.clone()),
            InputKind::Frozen(_, Err(cause))
            | InputKind::Scanned(.., Err(cause))
            | InputKind::Refs(_, Err(cause))
            | InputKind::Diff(.., Err(cause))
            | InputKind::GateDone {
                outcome: Err(cause), ..
            }
            | InputKind::ReviewInput(_, Err(cause))
            | InputKind::Manifest(_, Err(cause)) => cause,
            _ => return None,
        };
        Some(cause.fault())
    }

    /// The order it is for; `None` where it concerns the folder, every order or a new one.
    pub fn order(&self) -> Option<&OrderId> {
        match self {
            InputKind::Approve(id)
            | InputKind::CommentSpec(id, _)
            | InputKind::DiffOpened(id)
            | InputKind::Accept { order: id, .. }
            | InputKind::KeepBranch { order: id, .. }
            | InputKind::Publish { order: id, .. }
            | InputKind::BackToBuilder(id, _)
            | InputKind::ChangeCriteria(id, _)
            | InputKind::ChangeOption(id, _)
            | InputKind::ByHand(id)
            | InputKind::BackToLeitstand(id)
            | InputKind::Edited(id)
            | InputKind::Abort(id)
            | InputKind::Delete(id)
            | InputKind::Continue(id)
            | InputKind::Answer { order: id, .. }
            | InputKind::AnswerQuestions { order: id, .. }
            | InputKind::ApproveSplit { order: id, .. }
            | InputKind::TakeIssueChange(id)
            | InputKind::IssueRead { order: id, .. }
            | InputKind::Session(id, ..)
            | InputKind::SessionStarted { order: id, .. }
            | InputKind::SessionFailed { order: id, .. }
            | InputKind::Done { order: id, .. }
            | InputKind::Verified { order: id, .. }
            | InputKind::Frozen(id, _)
            | InputKind::Scanned(id, ..)
            | InputKind::Refs(id, _)
            | InputKind::Diff(id, ..)
            | InputKind::GateDone { order: id, .. }
            | InputKind::ReviewInput(id, _)
            | InputKind::Manifest(id, _)
            | InputKind::Compared(id, ..) => Some(id),
            InputKind::LogFailed(failure) => Some(&failure.order),
            InputKind::Resume(id) => id.as_ref(),
            InputKind::NewOrder { .. }
            | InputKind::ConfirmGates(_)
            | InputKind::Rules(_)
            | InputKind::Agents(_)
            | InputKind::Quota(_)
            | InputKind::Day(_)
            | InputKind::Metrics(_)
            | InputKind::Sleep
            | InputKind::Wake
            | InputKind::Battery(_)
            | InputKind::Windows(_)
            | InputKind::Quit
            | InputKind::Tick => None,
        }
    }

    /// Whether the user gave it, so an order that does not take it says so.
    pub fn commands(&self) -> bool {
        matches!(
            self,
            InputKind::NewOrder { .. }
                | InputKind::Approve(_)
                | InputKind::CommentSpec(..)
                | InputKind::DiffOpened(_)
                | InputKind::Accept { .. }
                | InputKind::KeepBranch { .. }
                | InputKind::Publish { .. }
                | InputKind::BackToBuilder(..)
                | InputKind::ChangeCriteria(..)
                | InputKind::ChangeOption(..)
                | InputKind::ByHand(_)
                | InputKind::BackToLeitstand(_)
                | InputKind::Edited(_)
                | InputKind::Abort(_)
                | InputKind::Delete(_)
                | InputKind::Resume(_)
                | InputKind::Continue(_)
                | InputKind::Answer { .. }
                | InputKind::AnswerQuestions { .. }
                | InputKind::ApproveSplit { .. }
                | InputKind::ConfirmGates(_)
                | InputKind::TakeIssueChange(_)
        )
    }
}
