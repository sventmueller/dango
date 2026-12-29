//! One work order's state: nothing but its log's events applied in turn, so the running factory and
//! a restart after a crash arrive at the same order. Only the factory changes it; a view reads it through methods
//! (E98).

use serde::Serialize;

mod apply;
mod family;
mod ground;
mod parts;
mod stand;

pub use family::{Family, Waited};
pub(crate) use ground::{Ground, Missing};
pub use parts::{Acceptance, Accounts, Crew, Review, Work};

use crate::criteria::Criterion;
use crate::event::{BaseRef, Event, OrderOptions, Phase, PromptKind, TurnOutcome};
use crate::evidence::{Deviation, Provenance, StationCost};
use crate::ids::{CheckpointThreadName, OperationId, OrderId, PromptId, RequestId, ResumeId, SessionKey, StartId};
use crate::limits::TurnWatch;
use crate::log::{LOG_VERSION, LogEntry};
use crate::options::RiskChoice;
use crate::routing::{RankEntry, Vendor};
use crate::station::{Condition, RiskClass, Role, Stage, Station};
use crate::time::Stamp;
use stand::Stand;

/// A role's session in an order.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Slot {
    session: SessionKey,
    entry: RankEntry,
    index: usize,
    vendor: Vendor,
    resume: Option<ResumeId>,
    alive: bool,
}

impl Slot {
    /// The app's id of the session.
    pub fn session(&self) -> &SessionKey {
        &self.session
    }

    /// The entry of the ranked list it runs.
    pub fn entry(&self) -> &RankEntry {
        &self.entry
    }

    /// The entry's place in the list.
    pub fn index(&self) -> usize {
        self.index
    }

    pub fn vendor(&self) -> Vendor {
        self.vendor
    }

    /// What resumes it after its process ended.
    pub fn resume(&self) -> Option<&ResumeId> {
        self.resume.as_ref()
    }

    /// Whether its process runs.
    pub fn alive(&self) -> bool {
        self.alive
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Turn {
    prompt: PromptId,
    role: Role,
    kind: PromptKind,
    watch: TurnWatch,
    queued: u32,
    ended: Option<TurnOutcome>,
    answer: Option<String>,
    started_wall: u64,
}

impl Turn {
    pub fn prompt(&self) -> PromptId {
        self.prompt
    }

    pub fn role(&self) -> Role {
        self.role
    }

    /// What it asks for.
    pub fn kind(&self) -> PromptKind {
        self.kind
    }

    /// What the stall rule watches.
    pub fn watch(&self) -> &TurnWatch {
        &self.watch
    }

    /// Messages of the user waiting in the driver's queue.
    pub fn queued(&self) -> u32 {
        self.queued
    }

    /// The outcome, once the agent reported it while subagents, background entries or queued messages still ran.
    pub fn ended(&self) -> Option<&TurnOutcome> {
        self.ended.as_ref()
    }
}

/// When the order entered a station.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Visit {
    pub station: Station,
    pub at: Stamp,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Order {
    id: OrderId,
    title: String,
    goal: String,
    criteria: Vec<Criterion>,
    options: OrderOptions,
    base: BaseRef,
    stage: Stage,
    created: Stamp,
    updated: Stamp,
    /// Its station and what the factory waits for there.
    #[serde(flatten)]
    stand: Stand,
    reached: Station,
    condition: Condition,
    /// Its worktree, branch and operations.
    #[serde(flatten)]
    work: Work,
    /// Its sessions and turns.
    #[serde(flatten)]
    crew: Crew,
    /// What its specification, gates and reviewer found.
    #[serde(flatten)]
    review: Review,
    #[serde(flatten)]
    acceptance: Acceptance,
    deviations: Vec<Deviation>,
    by_hand: bool,
    /// What it spent.
    #[serde(flatten)]
    accounts: Accounts,
    request: Option<RequestId>,
    /// How long it waited for the user.
    #[serde(flatten)]
    waited: Waited,
    visits: Vec<Visit>,
    provenance: Vec<Provenance>,
    agreed: Option<Vec<Criterion>>,
    issue_update: Option<String>,
    /// What its agent read of connected services, in turn.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    reads: Vec<crate::services::ServiceRead>,
    /// Its planner's questions, its split and its sub-orders.
    #[serde(flatten)]
    family: Family,
    seq: u64,
    /// The entry that began waiting for a session's start last.
    #[serde(skip)]
    start: Option<StartId>,
    /// A newer build wrote on in its log, so this one only shows it.
    #[serde(skip)]
    newer: bool,
}

impl Order {
    /// The order a `Created` event makes; `None` for any other event.
    pub(crate) fn create(id: OrderId, at: Stamp, event: &Event) -> Option<Order> {
        let Event::Created {
            title,
            goal,
            criteria,
            options,
            base,
            stage,
        } = event
        else {
            return None;
        };
        Some(Order {
            id,
            title: title.clone(),
            goal: goal.clone(),
            criteria: criteria.clone(),
            options: options.clone(),
            base: base.clone(),
            stage: *stage,
            created: at,
            updated: at,
            stand: Stand::new(Station::Intake, Phase::Idle),
            reached: Station::Intake,
            condition: Condition::Running,
            work: Work::default(),
            crew: Crew::default(),
            review: Review::default(),
            acceptance: Acceptance::default(),
            deviations: Vec::new(),
            by_hand: false,
            accounts: Accounts::default(),
            request: None,
            waited: Waited::default(),
            visits: vec![Visit {
                station: Station::Intake,
                at,
            }],
            provenance: Vec::new(),
            agreed: None,
            issue_update: None,
            reads: Vec::new(),
            family: Family::default(),
            seq: 1,
            start: None,
            newer: false,
        })
    }

    /// The order as its log's `entries` say, the way a restart finds it before it forgets what only running processes
    /// knew; `None` when they do not begin with its creation. Entries of other orders are passed over.
    pub fn replay<'a>(entries: impl IntoIterator<Item = &'a LogEntry>) -> Option<Order> {
        let mut entries = entries.into_iter();
        let first = entries.next()?;
        let mut order = Order::create(first.order.clone(), first.at, &first.event)?;
        order.apply(first);
        for entry in entries.filter(|e| e.order == first.order) {
            order.apply(entry);
        }
        Some(order)
    }

    /// The log entry for `event` at `at`, applied to the order.
    pub(crate) fn record(&mut self, at: Stamp, event: Event) -> LogEntry {
        let entry = LogEntry {
            v: LOG_VERSION,
            order: self.id.clone(),
            seq: self.seq,
            at,
            event,
        };
        self.apply(&entry);
        entry
    }

    /// Its sessions and turns, for what the running sessions show of them outside the log.
    pub(crate) fn crew_mut(&mut self) -> &mut Crew {
        &mut self.crew
    }

    /// Moves the running turn's clock by `ms` the Mac slept, and a retry's due time with it.
    pub(crate) fn shift(&mut self, ms: u64) {
        if let Some(turn) = &mut self.crew.turn {
            turn.watch.shift(ms);
        }
        self.crew.retry_due = self.crew.retry_due.map(|due| due.after(ms));
    }

    /// Pauses the order without a log entry, because its log cannot be written; a restart finds it as its log says.
    pub(crate) fn pause_unlogged(&mut self, reason: crate::station::PauseReason) {
        self.condition = Condition::Paused(reason);
    }

    /// Keeps the order as it was read, since a newer build wrote on in its log.
    pub(crate) fn hold_for_newer(&mut self) {
        self.newer = true;
        if !self.finished() {
            self.pause_unlogged(crate::station::PauseReason::LogUnwritable);
        }
    }

    /// `phase` if it is one of the order's station, else idle.
    pub(crate) fn phase_here(&self, phase: Phase) -> Phase {
        Stand::new(self.station(), phase).phase()
    }

    /// Forgets what only a running process knew: the turn, its timers, and which sessions are alive.
    pub(crate) fn forget_processes(&mut self) {
        self.crew.turn = None;
        self.crew.retry_due = None;
        for slot in self.crew.sessions.values_mut() {
            slot.alive = false;
        }
    }

    /// The place of its next log entry.
    pub(crate) fn seq(&self) -> u64 {
        self.seq
    }

    /// The next operation id, `<order>-<n>`.
    pub(crate) fn next_op(&self) -> OperationId {
        OperationId(format!("{}-{}", self.id, self.work.next_op))
    }

    pub fn id(&self) -> &OrderId {
        &self.id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn goal(&self) -> &str {
        &self.goal
    }

    pub fn criteria(&self) -> &[Criterion] {
        &self.criteria
    }

    pub fn options(&self) -> &OrderOptions {
        &self.options
    }

    pub fn reads(&self) -> &[crate::services::ServiceRead] {
        &self.reads
    }

    pub fn base(&self) -> &BaseRef {
        &self.base
    }

    pub fn stage(&self) -> Stage {
        self.stage
    }

    /// Whether a planner writes its specification: from stage 2 on, unless the user chose the course without one.
    pub fn plans(&self) -> bool {
        self.stage != Stage::One && self.options.flow == crate::options::Flow::Planned
    }

    /// Whether another agent judges the work before the user does.
    pub fn is_reviewed(&self) -> bool {
        self.stage != Stage::One && self.options.flow.is_reviewed()
    }

    /// The release of its issue, which lets a single agent carry it out without G1.
    pub fn issue_release(&self) -> Option<&crate::release::IssueRelease> {
        self.options.issue.as_ref().and_then(|issue| issue.release())
    }

    /// The role that writes its specification: the scout for a rule proposal, else the planner.
    pub fn spec_role(&self) -> Role {
        if self.options.rule_proposal {
            Role::Scout
        } else {
            Role::Planner
        }
    }

    pub fn created(&self) -> Stamp {
        self.created
    }

    pub fn updated(&self) -> Stamp {
        self.updated
    }

    pub fn station(&self) -> Station {
        self.stand.station()
    }

    /// The furthest station it has begun.
    pub fn reached(&self) -> Station {
        self.reached
    }

    pub fn condition(&self) -> &Condition {
        &self.condition
    }

    /// What the factory waits for while it runs.
    pub fn phase(&self) -> Phase {
        self.stand.phase()
    }

    /// The start of a session it waits for, which its answer has to name.
    pub fn awaited_start(&self) -> Option<StartId> {
        self.start.filter(|_| matches!(self.phase(), Phase::Starting { .. }))
    }

    /// Whether a newer build wrote on in its log: it is shown as far as this build reads it, and nothing runs for it.
    pub fn newer(&self) -> bool {
        self.newer
    }

    /// Its worktree, branch and the operations on them.
    pub fn work(&self) -> &Work {
        &self.work
    }

    pub fn crew(&self) -> &Crew {
        &self.crew
    }

    /// What its specification, gates and reviewer found.
    pub fn review(&self) -> &Review {
        &self.review
    }

    pub fn acceptance(&self) -> &Acceptance {
        &self.acceptance
    }

    /// What its sessions spent and how long they ran.
    pub fn accounts(&self) -> &Accounts {
        &self.accounts
    }

    /// The session that works now or worked last: of the running turn, else of the station's role.
    pub fn current(&self) -> Option<&Slot> {
        let role = self.crew.turn.as_ref().map(Turn::role).unwrap_or(match self.station() {
            Station::Spec => self.spec_role(),
            Station::Review => Role::Reviewer,
            _ => Role::Builder,
        });
        self.crew
            .sessions
            .get(&role)
            .or_else(|| self.crew.sessions.get(&Role::Builder))
    }

    /// The expected risk class: the user's choice, else the planner's proposal, else low.
    pub fn expected_risk(&self) -> RiskClass {
        match self.options.risk {
            RiskChoice::Fixed(class) => class,
            RiskChoice::Automatic => self.review.spec_risk.unwrap_or_default(),
        }
    }

    /// The risk class the gates run for: the measured one, which can only raise the expected one.
    pub fn risk(&self) -> RiskClass {
        let measured = self
            .review
            .classification
            .as_ref()
            .map(|c| c.measured)
            .unwrap_or_default();
        self.expected_risk().max(measured)
    }

    /// The deviations so far, in the evidence package's fixed order.
    pub fn deviations(&self) -> &[Deviation] {
        &self.deviations
    }

    pub fn by_hand(&self) -> bool {
        self.by_hand
    }

    pub fn costs(&self) -> Vec<StationCost> {
        let mut out = Vec::new();
        for pair in self.visits.windows(2) {
            out.push((pair[0].station, pair[1].at.wall.saturating_sub(pair[0].at.wall)));
        }
        if let Some(last) = self.visits.last() {
            out.push((last.station, self.updated.wall.saturating_sub(last.at.wall)));
        }
        let mut costs: Vec<StationCost> = Vec::new();
        for (station, ms) in out {
            match costs.iter_mut().find(|c| c.station == Some(station)) {
                Some(cost) => cost.runtime_ms += ms,
                None => costs.push(StationCost {
                    station: Some(station),
                    spend: self.accounts.costs.get(&station).copied().unwrap_or_default(),
                    runtime_ms: ms,
                }),
            }
        }
        costs
    }

    pub fn request(&self) -> Option<&RequestId> {
        self.request.as_ref()
    }

    /// Since when it waits for the user, and how long it waited.
    pub fn waited(&self) -> &Waited {
        &self.waited
    }

    /// When it entered each station.
    pub fn visits(&self) -> &[Visit] {
        &self.visits
    }

    /// Where each turn's work came from.
    pub fn provenance(&self) -> &[Provenance] {
        &self.provenance
    }

    /// Whether the builder's next prompt asks it to confirm the criteria or object to them: until it gave its word
    /// on the criteria as they stand, or the user overruled its objection; never for a single agent without criteria.
    pub fn contract_due(&self) -> bool {
        let none = self.criteria.is_empty() && !self.options.flow.is_reviewed();
        !none && self.agreed.as_deref() != Some(self.criteria.as_slice())
    }

    /// The issue's description as it reads now, while it differs from what the order froze and the user has not
    /// taken it over.
    pub fn issue_update(&self) -> Option<&str> {
        self.issue_update.as_deref()
    }

    /// Whether a step of publishing runs now: the scan of the outgoing text, or an operation.
    pub fn publishing(&self) -> bool {
        matches!(self.phase(), Phase::PublishScan | Phase::Publishing { .. })
    }

    /// Whether the user may publish it now: done with its branch kept, nothing of it on its way, and not everything out
    /// yet.
    pub fn can_publish(&self) -> bool {
        self.station() == Station::Done
            && self.condition != Condition::Aborted
            && self.work.branch_kept
            && !self.publishing()
            && self.work.ops.is_empty()
            && !self.published()
    }

    /// Whether everything went out: the merge request is there, and the issue's comment if the order came from one.
    pub fn published(&self) -> bool {
        self.work
            .publication
            .as_ref()
            .is_some_and(|p| p.change.is_some() && (self.options.issue.is_none() || p.comment.is_some()))
    }

    /// Whether its log and evidence may go: 90 days after it was done or aborted, wall clock `now`.
    pub fn retention_over(&self, now: u64) -> bool {
        const KEEP_MS: u64 = 90 * 24 * 60 * 60 * 1000;
        self.finished() && now.saturating_sub(self.updated.wall) > KEEP_MS
    }

    /// Whether it is done or aborted.
    pub fn finished(&self) -> bool {
        self.station() == Station::Done || self.condition == Condition::Aborted
    }

    /// Whether it was aborted and its cleanup stopped before everything was removed, so the user can have it tried again.
    pub fn cleanup_due(&self) -> bool {
        self.condition == Condition::Aborted
            && self.phase() == Phase::Idle
            && self.work.ops.is_empty()
            && self.work.left_behind()
    }

    /// Its planner's questions, its split and its sub-orders.
    pub fn family(&self) -> &Family {
        &self.family
    }

    pub fn checkpoint_threads(&self) -> Vec<CheckpointThreadName> {
        self.crew
            .sessions
            .keys()
            .map(|role| self.id.checkpoint_thread(*role))
            .collect()
    }
}
