//! The parts of an order's state, each kept by its own concern: its worktree and operations, its sessions and turns,
//! its review, its acceptance and what it spent.

use std::collections::BTreeMap;

use serde::Serialize;

use super::{Slot, Turn};
use crate::budget::{Metering, Spend, UsageReport};
use crate::event::{Action, TurnOutcome};
use crate::evidence::{Evidence, GateRecord, Invalidation, ManifestEntry};
use crate::fault::Fault;
use crate::ids::{CommitHash, Fingerprint, FrozenDir, HunkId, OperationId, PromptId, TreeHash, WorktreePath};
use crate::relevance::Classification;
use crate::routing::{Agent, Vendor};
use crate::station::{RiskClass, Role, Station};
use crate::time::Millis;
use crate::verdict::Round;

/// An order's worktree, branch and the operations on them.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Work {
    pub(super) worktree: Option<WorktreePath>,
    pub(super) frozen: Option<FrozenDir>,
    pub(super) copied: Vec<ManifestEntry>,
    pub(super) head: Option<(CommitHash, TreeHash)>,
    pub(super) next_op: u64,
    pub(super) ops: BTreeMap<OperationId, Action>,
    pub(super) conflicted: bool,
    pub(super) taken_over: bool,
    pub(super) branch_kept: bool,
    pub(super) checkpoints_removed: bool,
    pub(super) unfinished_worktree: bool,
    pub(super) cleanup_fault: Option<Fault>,
    pub(super) publication: Option<crate::publish::Publication>,
}

impl Default for Work {
    fn default() -> Self {
        Work {
            worktree: None,
            frozen: None,
            copied: Vec::new(),
            head: None,
            next_op: 1,
            ops: BTreeMap::new(),
            conflicted: false,
            taken_over: false,
            branch_kept: false,
            checkpoints_removed: false,
            unfinished_worktree: false,
            cleanup_fault: None,
            publication: None,
        }
    }
}

impl Work {
    /// Its worktree, once prepared.
    pub fn worktree(&self) -> Option<&WorktreePath> {
        self.worktree.as_ref()
    }

    /// Where its agent configuration is frozen.
    pub fn frozen(&self) -> Option<&FrozenDir> {
        self.frozen.as_ref()
    }

    /// The files copied into its worktree, with hashes.
    pub fn copied(&self) -> &[ManifestEntry] {
        &self.copied
    }

    /// The head commit of its branch and its tree.
    pub fn head(&self) -> Option<(&CommitHash, &TreeHash)> {
        self.head.as_ref().map(|(commit, tree)| (commit, tree))
    }

    /// The operations begun and not finished, after a restart the ones to verify.
    pub(crate) fn open_ops(&self) -> &BTreeMap<OperationId, Action> {
        &self.ops
    }

    /// What the operation `op` does, while it is begun and not finished.
    pub fn open_operation(&self, op: &OperationId) -> Option<&Action> {
        self.ops.get(op)
    }

    /// How many operations are begun and not finished.
    pub fn open_operations(&self) -> usize {
        self.ops.len()
    }

    /// Whether the target conflicted with its work and has not been merged in since, so its base is older than what
    /// the builder merges.
    pub(crate) fn conflicted(&self) -> bool {
        self.conflicted
    }

    pub fn taken_over(&self) -> bool {
        self.taken_over
    }

    /// Whether the user kept the order's branch instead of taking it over.
    pub fn branch_kept(&self) -> bool {
        self.branch_kept
    }

    /// Where its way to GitHub or GitLab stands, once the user asked for it.
    pub fn publication(&self) -> Option<&crate::publish::Publication> {
        self.publication.as_ref()
    }

    pub fn checkpoints_removed(&self) -> bool {
        self.checkpoints_removed
    }

    /// Whether a preparation began that gave no worktree, whose folder and branch may lie on the disk all the same.
    pub fn unfinished_worktree(&self) -> bool {
        self.unfinished_worktree
    }

    /// Why the last try to remove its checkpoints or its worktree failed, until the next one.
    pub fn cleanup_fault(&self) -> Option<&Fault> {
        self.cleanup_fault.as_ref()
    }

    /// Whether a cleanup still has something to remove.
    pub fn left_behind(&self) -> bool {
        self.worktree.is_some() || self.unfinished_worktree || self.cleanup_fault.is_some()
    }

    /// Notes that `action` begins.
    pub(super) fn begun(&mut self, action: &Action) {
        if matches!(action, Action::PrepareWorktree { .. }) {
            self.unfinished_worktree = true;
        }
        if action.cleans() {
            self.cleanup_fault = None;
        }
    }
}

/// An order's sessions and their turns.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Crew {
    pub(super) sessions: BTreeMap<Role, Slot>,
    pub(super) turn: Option<Turn>,
    pub(super) next_prompt: u64,
    pub(super) turns: BTreeMap<Station, u32>,
    pub(super) visit_turns: u32,
    pub(super) attempts: u32,
    pub(super) excluded: Vec<usize>,
    pub(super) retry_due: Option<Millis>,
    pub(super) builders: Vec<Vendor>,
    pub(super) interventions: u32,
    pub(super) switching: Option<(Role, Agent)>,
    pub(super) switched: bool,
}

impl Default for Crew {
    fn default() -> Self {
        Crew {
            sessions: BTreeMap::new(),
            turn: None,
            next_prompt: 1,
            turns: BTreeMap::new(),
            visit_turns: 0,
            attempts: 0,
            excluded: Vec::new(),
            retry_due: None,
            builders: Vec::new(),
            interventions: 0,
            switching: None,
            switched: false,
        }
    }
}

impl Crew {
    pub fn session(&self, role: Role) -> Option<&Slot> {
        self.sessions.get(&role)
    }

    pub fn turn(&self) -> Option<&Turn> {
        self.turn.as_ref()
    }

    pub(crate) fn next_prompt(&self) -> PromptId {
        PromptId(self.next_prompt)
    }

    pub fn turns_in(&self, station: Station) -> u32 {
        self.turns.get(&station).copied().unwrap_or(0)
    }

    /// The turns taken since the order last entered its station, which the turn limit and the window rule count.
    pub fn visit_turns(&self) -> u32 {
        self.visit_turns
    }

    /// The failed attempts of the current station run.
    pub fn attempts(&self) -> u32 {
        self.attempts
    }

    /// Entries of the ranked list that failed in this station run.
    pub fn excluded(&self) -> &[usize] {
        &self.excluded
    }

    pub fn retry_due(&self) -> Option<Millis> {
        self.retry_due
    }

    /// The vendors that built.
    pub fn builders(&self) -> &[Vendor] {
        &self.builders
    }

    /// How often the user wrote into a session.
    pub fn interventions(&self) -> u32 {
        self.interventions
    }

    /// Whether another entry took over a station, which keeps the order out of the first-pass rate.
    pub fn switched(&self) -> bool {
        self.switched
    }

    /// Notes what the session shows now, for the stall rule.
    pub(crate) fn watch(
        &mut self,
        now: Millis,
        running: bool,
        tool: Option<Millis>,
        subagents: u32,
        background: u32,
        queued: u32,
    ) {
        if let Some(turn) = &mut self.turn {
            turn.watch.saw(now, running, tool, subagents, background);
            turn.queued = queued;
        }
    }

    /// Notes an event of the session at `now`.
    pub(crate) fn touch(&mut self, now: Millis) {
        if let Some(turn) = &mut self.turn {
            turn.watch.touch(now);
        }
    }

    /// Keeps the outcome and answer of a turn whose subagents still run.
    pub(crate) fn hold_outcome(&mut self, outcome: TurnOutcome, answer: Option<String>) {
        if let Some(turn) = &mut self.turn {
            turn.ended = Some(outcome);
            turn.answer = answer;
        }
    }

    /// Takes the held answer of the running turn.
    pub(crate) fn take_answer(&mut self) -> Option<String> {
        self.turn.as_mut().and_then(|t| t.answer.take())
    }
}

/// What an order's specification, gates and reviewer found.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Review {
    pub(super) rounds: u32,
    pub(super) review_log: Vec<Round>,
    pub(super) gates: Vec<GateRecord>,
    pub(super) classification: Option<Classification>,
    pub(super) acknowledged: bool,
    pub(super) evidence: Option<Evidence>,
    pub(super) diff_opened: bool,
    pub(super) findings: Option<String>,
    pub(super) comment: Option<String>,
    pub(super) spec: Option<String>,
    pub(super) spec_risk: Option<RiskClass>,
    pub(super) approved: bool,
    pub(super) g1_skipped: bool,
}

impl Review {
    /// The review rounds that did not pass.
    pub fn rounds(&self) -> u32 {
        self.rounds
    }

    pub fn log(&self) -> &[Round] {
        &self.review_log
    }

    /// The review row of the current review.
    pub fn gates(&self) -> &[GateRecord] {
        &self.gates
    }

    /// The last classification of the diff.
    pub fn classification(&self) -> Option<&Classification> {
        self.classification.as_ref()
    }

    /// Whether the user let the last classification pass.
    pub fn acknowledged(&self) -> bool {
        self.acknowledged
    }

    /// The evidence, valid or not.
    pub fn evidence(&self) -> Option<&Evidence> {
        self.evidence.as_ref()
    }

    pub fn diff_opened(&self) -> bool {
        self.diff_opened
    }

    /// The findings that go to the builder next.
    pub fn findings(&self) -> Option<&str> {
        self.findings.as_deref()
    }

    /// The user's comment that goes to the builder next.
    pub fn comment(&self) -> Option<&str> {
        self.comment.as_deref()
    }

    pub fn spec(&self) -> Option<&str> {
        self.spec.as_deref()
    }

    /// Whether G1 approved the specification.
    pub fn approved(&self) -> bool {
        self.approved
    }

    /// Whether G1 was skipped: in stage 1, where the user wrote the specification, or for class low.
    pub fn g1_skipped(&self) -> bool {
        self.g1_skipped
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Acceptance {
    pub(super) accepted: Option<Fingerprint>,
    pub(super) reaccept: Option<Invalidation>,
    pub(super) rejected: Vec<HunkId>,
    pub(super) partial: bool,
    pub(super) partial_tree: Option<TreeHash>,
    pub(super) kept: bool,
}

impl Acceptance {
    /// The fingerprint G2 accepted.
    pub fn accepted(&self) -> Option<&Fingerprint> {
        self.accepted.as_ref()
    }

    /// Why the state G2 accepted no longer holds, while the order goes through review and acceptance again.
    pub fn reacceptance(&self) -> Option<Invalidation> {
        self.reaccept
    }

    /// The hunks the last acceptance rejected.
    pub fn rejected(&self) -> Option<&[HunkId]> {
        Some(self.rejected.as_slice())
    }

    /// Whether the acceptance rejected hunks, so it closes once the new state passes.
    pub fn partial(&self) -> bool {
        self.partial
    }

    /// The tree the partial acceptance closes for: the state committed after its hunks were reversed.
    pub(crate) fn partial_tree(&self) -> Option<&TreeHash> {
        self.partial_tree.as_ref()
    }

    /// Whether G2 stands after the base moved without changing the diff.
    pub fn kept(&self) -> bool {
        self.kept
    }
}

/// What an order's sessions spent and how long they ran.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Accounts {
    pub(super) spend: Spend,
    pub(super) costs: BTreeMap<Station, Spend>,
    pub(super) role_spend: BTreeMap<Role, Spend>,
    pub(super) role_runtime: BTreeMap<Role, u64>,
    pub(super) metering: Metering,
    pub(super) usage: BTreeMap<Role, UsageReport>,
}

impl Accounts {
    pub fn spend(&self) -> &Spend {
        &self.spend
    }

    /// What `role`'s sessions spent for it and how long they ran (ms).
    pub fn role_use(&self, role: Role) -> (Spend, u64) {
        (
            self.role_spend.get(&role).copied().unwrap_or_default(),
            self.role_runtime.get(&role).copied().unwrap_or(0),
        )
    }

    /// Which units could be counted.
    pub fn metering(&self) -> Metering {
        self.metering
    }

    /// The last usage report of `role`'s thread that its spending was counted up to.
    pub fn usage_counted(&self, role: Role) -> Option<&UsageReport> {
        self.usage.get(&role)
    }
}

#[cfg(test)]
mod tests {
    use crate::event::{BaseRef, Event, OrderOptions};
    use crate::ids::{BranchName, CommitHash, OrderId};
    use crate::order::Order;
    use crate::station::Stage;
    use crate::time::Stamp;

    #[test]
    fn the_parts_serialise_as_fields_of_the_order_itself() {
        let created = Event::Created {
            title: "t".into(),
            goal: "g".into(),
            criteria: Vec::new(),
            options: OrderOptions::default(),
            base: BaseRef {
                branch: Some(BranchName::new("main")),
                commit: Some(CommitHash::new("c")),
            },
            stage: Stage::One,
        };
        let order = Order::create(OrderId("o-1".into()), Stamp::default(), &created).expect("a created order");
        let value = serde_json::to_value(&order).expect("orders serialise");
        for key in [
            "worktree",
            "next_op",
            "publication",
            "sessions",
            "turn",
            "switched",
            "rounds",
            "review_log",
            "spec_risk",
            "accepted",
            "partial_tree",
            "kept",
            "spend",
            "costs",
            "usage",
            "deviations",
        ] {
            assert!(value.get(key).is_some(), "{key} is missing from {value}");
        }
        for part in ["work", "crew", "review", "acceptance", "accounts"] {
            assert!(value.get(part).is_none(), "{part} is nested in {value}");
        }
    }
}
