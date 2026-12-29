//! What the app hands the factory: user commands, session events mapped into the factory's own types, results of
//! effects, and the clock. Every input comes with a [`Stamp`].

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::budget::{DailyAccount, UsageReport};
use crate::checks::Cause;
use crate::event::{BaseRef, OpResult, TurnOutcome};
use crate::fault::Fault;
use crate::gates::{CommandOutcome, SecretScan};
use crate::ids::{
    CommitHash, ConfirmationHash, Fingerprint, FrozenDir, HunkId, OperationId, OrderId, PromptId, RequestId, ResumeId,
    RunId, SessionKey, StartId,
};
use crate::log::LogFailure;
use crate::options::{NewOrder, OptionChange};
use crate::quota::QuotaObservation;
use crate::relevance::Change;
use crate::routing::{Agent, AgentStatus, Readiness};
use crate::time::{Millis, Stamp};
use crate::workflow::rules::Rules;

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
    /// A question in free text: the order waits for the user.
    Question,
    /// A permission outside the order's bounds that the path asks about, as long as orders may not refuse one
    /// themselves.
    OutsideBounds,
    /// A plan request, which the mode "Auftrag" refuses.
    Plan,
}

/// An event of an order's session, as the app maps it from the session driver.
#[derive(Debug, Clone, PartialEq)]
pub enum SessionEvent {
    /// Something happened; what the session shows now.
    Activity {
        /// The status is `Running`.
        running: bool,
        /// Since when the oldest running tool call runs.
        tool_since: Option<Millis>,
        subagents: u32,
        background: u32,
        /// Messages waiting in the driver's queue.
        queued: u32,
    },
    /// The turn of `prompt` ended with its typed outcome, with the agent's last message; `None` for a turn the user's
    /// own message started.
    TurnEnded {
        prompt: Option<PromptId>,
        outcome: TurnOutcome,
        /// The agent's final message, for the planner and the reviewer.
        answer: Option<String>,
    },
    Request {
        request: RequestId,
        kind: RequestKind,
        asked: crate::station::Asked,
    },
    /// A request was answered elsewhere, such as in the AI tab.
    Answered {
        request: RequestId,
    },
    Usage {
        report: UsageReport,
    },
    /// The stream had a gap; `reconciled` says whether messages, requests and usage were reconciled.
    Gap {
        reconciled: bool,
    },
    Exited,
    Intervened,
    /// The user switched the session's model.
    ModelSwitched {
        model: String,
    },
}

/// A ref of the main repository that changed during a turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefChange {
    /// The ref, such as `refs/heads/main`.
    pub name: String,
    /// Its value before, `None` when it was made.
    pub before: Option<CommitHash>,
    /// Its value after, `None` when it was deleted.
    pub after: Option<CommitHash>,
    /// The app made the change itself: a commit of the user, another order, a checkpoint.
    pub by_dango: bool,
}

/// What the reviewer reads of the order's work.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReviewInput {
    pub diff: String,
    pub commits: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum InputKind {
    /// New order from the sheet; `id` is the app's, unique in its data folder, `dirty` whether the working copy has
    /// uncommitted changes.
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
    DiffOpened(OrderId),
    /// G2: accept the evidence with `fingerprint`, rejecting `rejected` hunks.
    Accept {
        order: OrderId,
        /// The fingerprint the user saw.
        fingerprint: Fingerprint,
        rejected: Vec<HunkId>,
    },
    /// G2 without the take-over: accept the evidence with `fingerprint` and keep the order's branch, removing its
    /// worktree, so the user can bring it in by a merge request of their own where the app may not publish it.
    KeepBranch {
        order: OrderId,
        /// The fingerprint the user saw.
        fingerprint: Fingerprint,
        /// The hunks rejected, as with [`InputKind::Accept`].
        rejected: Vec<HunkId>,
    },
    /// The user's click on "Als Merge Request": with `fingerprint`, G2 that keeps the branch like
    /// [`InputKind::KeepBranch`] and publishes once the worktree is gone; without, publishing an order that is done
    /// with its branch kept, or trying again where it stopped. Pushes the branch, opens a merge request with `texts`,
    /// and comments the order's issue, after the secrets scan of everything that goes out.
    Publish {
        order: OrderId,
        /// The fingerprint the user saw, for G2 in the same click.
        fingerprint: Option<Fingerprint>,
        /// The hunks G2 rejects, as with [`InputKind::Accept`]; only with `fingerprint`.
        rejected: Vec<HunkId>,
        /// The texts in the user's words.
        texts: crate::publish::Outgoing,
    },
    BackToBuilder(OrderId, String),
    /// Change the criteria, one per line.
    ChangeCriteria(OrderId, String),
    ChangeOption(OrderId, OptionChange),
    ByHand(OrderId),
    BackToLeitstand(OrderId),
    /// The user edited the order's worktree in its review while it waited for G2: a new state, committed and reviewed
    /// again.
    Edited(OrderId),
    Abort(OrderId),
    /// Delete the finished order: it leaves the factory, and its log, specification and kept reports go.
    Delete(OrderId),
    /// Resume one order, or all paused ones.
    Resume(Option<OrderId>),
    /// Let a wait pass: a changed agent configuration, a ref change, a late G1, a cancelled turn, a failed station.
    Continue(OrderId),
    Answer {
        order: OrderId,
        request: RequestId,
        text: String,
    },
    /// Answer the planner's questions, one answer per question in their order; fewer leave the rest open.
    AnswerQuestions {
        order: OrderId,
        answers: Vec<String>,
    },
    /// G1 for the planner's split with the user's edits, applied in turn; [`InputKind::Approve`] approves it as
    /// proposed. The parts become orders of their own.
    ApproveSplit {
        order: OrderId,
        edits: Vec<crate::split::SplitEdit>,
    },
    /// The user confirmed the gate command set of this hash.
    ConfirmGates(ConfirmationHash),
    /// Take the change of the order's issue over, as the user's word.
    TakeIssueChange(OrderId),
    /// The order's agent read over a connection.
    ServiceRead {
        order: OrderId,
        read: crate::services::ServiceRead,
    },
    /// The order's issue, read again, has this description; never its comments.
    IssueRead {
        order: OrderId,
        /// The issue's description as it reads now.
        body: String,
    },
    /// The rule set: user defaults, workflow file and confirmations merged.
    Rules(Box<Rules>),
    /// What the app knows about each path.
    Agents(BTreeMap<Agent, AgentStatus>),
    Quota(QuotaObservation),
    /// The daily account across projects, or why nobody knows what the day spent.
    Day(Result<DailyAccount, Cause>),
    /// The figures of the folder's order logs, for routing's tie-break.
    Metrics(Box<crate::metrics::Metrics>),
    Session(OrderId, SessionKey, SessionEvent),
    SessionStarted {
        order: OrderId,
        /// The start it answers.
        start: StartId,
        session: SessionKey,
        /// What resumes it after its process ended.
        resume: Option<ResumeId>,
    },
    /// A session could not start: sign-in or start failure.
    SessionFailed {
        order: OrderId,
        /// The start it answers.
        start: StartId,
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
    Frozen(OrderId, Result<FrozenDir, Cause>),
    Scanned(OrderId, RunId, Result<SecretScan, Cause>),
    Refs(OrderId, Result<Vec<RefChange>, Cause>),
    Diff(OrderId, RunId, Result<Vec<Change>, Cause>),
    GateDone {
        order: OrderId,
        run_id: RunId,
        index: usize,
        /// How the command ended, or why it could not run.
        outcome: Result<CommandOutcome, Cause>,
    },
    ReviewInput(OrderId, Result<ReviewInput, Cause>),
    /// The manifest of inputs outside the tree, or why it could not be read.
    Manifest(OrderId, Result<crate::evidence::Manifest, Cause>),
    /// Whether the diff against the new base is byte for byte the old one, as a run compared them; a comparison that
    /// failed counts as different, so the user accepts again.
    Compared(OrderId, RunId, bool),
    /// The step's log could not be written for this order, so none of its effects ran.
    LogFailed(LogFailure),
    Sleep,
    Wake,
    Battery(bool),
    /// The folder lost its last window, or got one again.
    Windows(bool),
    /// The app quits: running orders pause with "app ended" before the supervisor stops their processes.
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
            | InputKind::ServiceRead { order: id, .. }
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
        matches!(self.source(), Source::User)
    }

    /// The order and the run of it whose result this is.
    pub(crate) fn run(&self) -> Option<(&OrderId, RunId)> {
        match self.source() {
            Source::Run(order, run) => Some((order, run)),
            Source::User | Source::App => None,
        }
    }

    fn source(&self) -> Source<'_> {
        match self {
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
            | InputKind::TakeIssueChange(_) => Source::User,
            InputKind::Scanned(order, run, _)
            | InputKind::Diff(order, run, _)
            | InputKind::Compared(order, run, _)
            | InputKind::GateDone { order, run_id: run, .. } => Source::Run(order, *run),
            InputKind::IssueRead { .. }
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
            | InputKind::Refs(..)
            | InputKind::ReviewInput(..)
            | InputKind::Manifest(..)
            | InputKind::LogFailed(_)
            | InputKind::Sleep
            | InputKind::Wake
            | InputKind::Battery(_)
            | InputKind::Windows(_)
            | InputKind::Quit
            | InputKind::Tick => Source::App,
        }
    }
}

/// Where an input comes from.
enum Source<'a> {
    User,
    /// A run of a check, whose result is stale once the order asked for another.
    Run(&'a OrderId, RunId),
    App,
}
