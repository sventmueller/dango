//! How each event changes an order (E167): the one place its state changes, for the running factory and a restart
//! alike.

use super::stand::Stand;
use super::{Order, Slot, Turn, Visit};
use crate::budget::UsageReport;
use crate::event::{Action, Event, OpResult, Phase, PromptKind, TurnOutcome};
use crate::evidence::{Deviation, Invalidation, Provenance, order_deviations};
use crate::ids::{OperationId, PromptId, ResumeId, SessionKey, StartId};
use crate::limits::TurnWatch;
use crate::log::LogEntry;
use crate::routing::{RankEntry, Vendor};
use crate::station::{Condition, Role, Station, WaitReason};
use crate::time::Stamp;

impl Order {
    pub(crate) fn apply(&mut self, entry: &LogEntry) {
        let at = entry.at;
        self.updated = at;
        self.seq = entry.seq + 1;
        match &entry.event {
            Event::Created { .. } => {}
            Event::OptionChanged { change } => self.change_option(change),
            Event::CriteriaChanged { criteria } => self.criteria.clone_from(criteria),
            Event::Entered { station } => self.enter(*station, at),
            Event::Skipped {
                station: Station::Spec, ..
            } => self.review.g1_skipped = true,
            Event::Skipped { .. } | Event::BackToLeitstand | Event::LeftoversStopped { .. } => {}
            Event::Condition { condition } => self.set_condition(condition.clone(), at),
            Event::Phase { phase } => {
                self.stand = Stand::new(self.station(), phase.clone());
                self.start = matches!(phase, Phase::Starting { .. }).then_some(StartId(entry.seq));
            }
            Event::Begun { op, action, .. } => {
                self.work.begun(action);
                self.work.ops.insert(op.clone(), action.clone());
                self.bump_op(op);
            }
            Event::Finished { op, result } => {
                if let OpResult::TakenOver { commit } = result {
                    self.family.land(commit, at);
                }
                self.finish(op, result);
            }
            Event::Dropped { op } => drop(self.work.ops.remove(op)),
            Event::Frozen { dir } => self.work.frozen = Some(dir.clone()),
            Event::Rebased { base } => self.base.commit = Some(base.clone()),
            Event::Head { commit, tree } => self.work.head = Some((commit.clone(), tree.clone())),
            Event::Asked { request } => self.request = Some(request.clone()),
            Event::Answered { request } => {
                if self.request.as_ref() == Some(request) {
                    self.request = None;
                }
            }
            Event::Classified { .. }
            | Event::Acknowledged
            | Event::Gate { .. }
            | Event::Reviewed { .. }
            | Event::Findings { .. }
            | Event::Sealed { .. }
            | Event::Invalidated { .. }
            | Event::Deviated { .. }
            | Event::Specified { .. }
            | Event::Approved
            | Event::Commented { .. }
            | Event::DiffOpened
            | Event::Accepted { .. }
            | Event::AcceptanceKept
            | Event::ByHand => self.apply_review(&entry.event),
            Event::BranchKept { dropped: false } => self.work.branch_kept = true,
            Event::BranchKept { dropped: true } => self.drop_partial(),
            Event::PublishRequested { texts } => {
                let publication = self.publication();
                publication.texts = texts.clone();
                publication.failure = None;
            }
            Event::PublishFailed { failure } => {
                if let Some(publication) = &mut self.work.publication {
                    publication.failure = Some(failure.clone());
                }
            }
            Event::CriteriaReplied { reply } => {
                if !matches!(reply, crate::contract::CriteriaReply::Objection(_)) {
                    self.agreed = Some(self.criteria.clone());
                }
            }
            Event::ObjectionOverruled => self.agreed = Some(self.criteria.clone()),
            Event::IssueChanged { body } => {
                let frozen = self.options.issue.as_ref().is_some_and(|o| o.unchanged(body));
                self.issue_update = (!frozen).then(|| body.clone());
            }
            Event::IssueTaken { origin } => {
                self.goal = origin.body.trim().to_string();
                self.options.issue = Some(Box::new(origin.clone()));
                self.issue_update = None;
            }
            Event::Clarifying { .. }
            | Event::Clarified { .. }
            | Event::SplitProposed { .. }
            | Event::SplitRefused { .. }
            | Event::SplitApproved { .. }
            | Event::DependencyDropped { .. } => self.apply_split(&entry.event),
            Event::SessionStarted { .. }
            | Event::SessionFailed { .. }
            | Event::SessionEnded { .. }
            | Event::Prompted { .. }
            | Event::TurnEnded { .. }
            | Event::TurnStopped { .. }
            | Event::Retry { .. }
            | Event::Spent { .. }
            | Event::Intervened { .. }
            | Event::ServiceRead { .. }
            | Event::ModelSwitched { .. }
            | Event::AgentSwitched { .. } => self.apply_session(&entry.event, at),
        }
    }

    fn apply_session(&mut self, event: &Event, at: Stamp) {
        match event {
            Event::SessionStarted {
                role,
                entry,
                index,
                vendor,
                session,
                resume,
                quota_unknown,
                same_vendor,
                tie_break,
                resumed,
            } => {
                self.start_session(*role, entry, *index, *vendor, session, resume.clone());
                if !*resumed {
                    self.accounts.usage.remove(role);
                }
                if *quota_unknown {
                    self.deviate(Deviation::QuotaUnknown);
                }
                if *same_vendor {
                    self.deviate(Deviation::SameVendorReview);
                }
                if let Some(note) = tie_break {
                    self.deviate(Deviation::TieBreak {
                        role: *role,
                        chosen: entry.clone(),
                        over: note.over.clone(),
                        percent: percent(note.rate),
                        over_percent: percent(note.over_rate),
                    });
                }
            }
            Event::ServiceRead { read } => self.reads.push(read.clone()),
            Event::SessionFailed { index, .. } => self.crew.excluded.push(*index),
            Event::SessionEnded { role } => {
                if let Some(slot) = self.crew.sessions.get_mut(role) {
                    slot.alive = false;
                }
            }
            Event::Prompted {
                prompt,
                role,
                kind,
                open,
            } => self.prompted(*prompt, *role, *kind, *open, at),
            Event::TurnEnded { prompt, outcome } => {
                self.count_runtime(*prompt, at);
                self.turn_ended(*prompt, outcome);
            }
            Event::TurnStopped { prompt, .. } => {
                self.count_runtime(*prompt, at);
                if self.crew.turn.as_ref().is_some_and(|t| t.prompt == *prompt) {
                    self.crew.turn = None;
                }
            }
            Event::Retry { counted, delay_ms, .. } => {
                if *counted {
                    self.crew.attempts += 1;
                }
                self.crew.retry_due = Some(at.mono.after(*delay_ms));
            }
            Event::Spent {
                role,
                spend,
                unmetered,
                total,
                ..
            } => self.spent(*role, spend, *unmetered, total.as_ref()),
            Event::Intervened { .. } => {
                self.crew.interventions += 1;
                let count = self.crew.interventions;
                self.deviations
                    .retain(|d| !matches!(d, Deviation::Interventions { .. }));
                self.deviate(Deviation::Interventions { count });
            }
            Event::ModelSwitched { role, model, vendor } => {
                if let Some(slot) = self.crew.sessions.get_mut(role) {
                    slot.entry.model = Some(model.clone());
                    slot.vendor = *vendor;
                }
                if *role == Role::Builder && !self.crew.builders.contains(vendor) {
                    self.crew.builders.push(*vendor);
                }
                self.deviate(Deviation::ModelSwitched {
                    role: *role,
                    model: model.clone(),
                });
            }
            Event::AgentSwitched { role, from, index, .. } => {
                self.crew.switching = Some((*role, from.clone()));
                self.crew.excluded.push(*index);
                if let Some(slot) = self.crew.sessions.get_mut(role) {
                    slot.alive = false;
                    slot.resume = None;
                }
            }
            _ => {}
        }
    }

    fn spent(&mut self, role: Role, spend: &crate::budget::Spend, unmetered: bool, total: Option<&UsageReport>) {
        if let Some(total) = total {
            self.accounts.usage.insert(role, *total);
        }
        self.accounts.spend.add(spend);
        self.accounts.role_spend.entry(role).or_default().add(spend);
        self.accounts.costs.entry(self.station()).or_default().add(spend);
        self.accounts.metering.unmetered |= unmetered;
        if unmetered {
            self.deviate(Deviation::Unmetered);
        }
    }

    fn apply_review(&mut self, event: &Event) {
        match event {
            Event::Classified { classification } => {
                self.review.classification = Some(classification.clone());
                self.review.acknowledged = false;
            }
            Event::Acknowledged => self.review.acknowledged = true,
            Event::Gate { record } => self.review.gates.push(record.clone()),
            Event::Reviewed { round } => self.review.review_log.push(round.clone()),
            Event::Findings { text, round } => {
                self.review.findings = Some(text.clone());
                self.review.rounds += u32::from(*round);
                self.drop_partial();
            }
            Event::Sealed { evidence } => self.review.evidence = Some((**evidence).clone()),
            Event::Invalidated { why } => {
                if let Some(evidence) = &mut self.review.evidence {
                    evidence.invalidate(*why);
                }
                if *why != Invalidation::PartialAcceptance {
                    self.drop_partial();
                }
                if *why != Invalidation::Base {
                    self.acceptance.kept = false;
                }
                if !self.acceptance.kept && self.acceptance.accepted.take().is_some() {
                    self.acceptance.reaccept = Some(*why);
                }
            }
            Event::Deviated { deviation } => {
                if *deviation == Deviation::BudgetOvershoot {
                    self.accounts.metering.overshoot = true;
                }
                self.deviate(deviation.clone());
            }
            Event::Specified { markdown, risk } => {
                self.review.spec = Some(markdown.clone());
                self.review.spec_risk = *risk;
                self.review.approved = false;
                self.review.findings = None;
                self.family.drop_proposal();
            }
            Event::Approved => self.review.approved = true,
            Event::Commented { role, text } => {
                if *role == Role::Builder {
                    self.review.comment = Some(text.clone());
                } else {
                    self.review.approved = false;
                    self.review.findings = Some(text.clone());
                }
            }
            Event::DiffOpened => self.review.diff_opened = true,
            Event::Accepted { fingerprint, rejected } => {
                self.acceptance.accepted = Some(fingerprint.clone());
                self.acceptance.reaccept = None;
                self.acceptance.partial = !rejected.is_empty();
                self.acceptance.partial_tree = None;
                self.acceptance.rejected.clone_from(rejected);
            }
            Event::AcceptanceKept => {
                self.acceptance.kept = true;
                self.deviate(Deviation::BaseUpdated);
            }
            Event::ByHand => {
                self.by_hand = true;
                self.deviate(Deviation::ByHand);
            }
            _ => {}
        }
    }

    fn apply_split(&mut self, event: &Event) {
        if self.family.apply(event) {
            self.review.spec = None;
            self.review.spec_risk = None;
        }
        match event {
            Event::Clarifying { .. } | Event::SplitProposed { .. } => self.review.findings = None,
            Event::SplitApproved { .. } => self.review.approved = true,
            Event::DependencyDropped { order } => {
                if let Some(part) = &mut self.options.part {
                    part.after.retain(|after| after != order);
                }
            }
            _ => {}
        }
    }

    fn change_option(&mut self, change: &crate::options::OptionChange) {
        use crate::options::OptionChange;
        match change {
            OptionChange::Risk(risk) => self.options.risk = *risk,
            OptionChange::Scope(scope) => self.options.scope.clone_from(scope),
            OptionChange::Budget(budget) => self.options.budget.clone_from(budget),
            OptionChange::Casting((role, entry)) => match entry {
                Some(entry) => {
                    self.options.casting.insert(*role, entry.clone());
                }
                None => {
                    self.options.casting.remove(role);
                }
            },
            OptionChange::SkipSpecApproval(on) => self.options.skip_spec_approval = *on,
        }
    }

    fn enter(&mut self, station: Station, at: Stamp) {
        self.stand = Stand::new(station, Phase::Idle);
        self.reached = self.reached.max(station);
        self.crew.visit_turns = 0;
        self.crew.attempts = 0;
        self.crew.excluded.clear();
        self.crew.retry_due = None;
        self.visits.push(Visit { station, at });
        if station == Station::Review {
            self.review.gates.clear();
        }
        if station == Station::Build {
            self.acceptance.kept = false;
            self.drop_partial();
        }
    }

    /// Voids a partial acceptance that has not closed yet, and with it the choice of keeping or publishing the branch
    /// made in the same click: the state it was given for is gone.
    fn drop_partial(&mut self) {
        if self.acceptance.partial {
            self.acceptance.partial = false;
            self.acceptance.partial_tree = None;
            self.work.branch_kept = false;
            self.work.publication = None;
        }
    }

    fn set_condition(&mut self, condition: Condition, at: Stamp) {
        if condition == Condition::Running
            && matches!(self.condition, Condition::Waiting(WaitReason::Question { .. }))
            && let (Some(since), Some(turn)) = (self.waited.since(), &mut self.crew.turn)
        {
            turn.watch.waited(since.mono, at.mono);
        }
        self.waited.set(condition.waits(), at);
        if condition == Condition::Running {
            self.crew.retry_due = None;
        }
        self.condition = condition;
    }

    fn bump_op(&mut self, op: &OperationId) {
        // Every operation is named with its number at the end; another name takes none of the numbers.
        if let Some(n) = op.0.rsplit('-').next().and_then(|n| n.parse::<u64>().ok()) {
            self.work.next_op = self.work.next_op.max(n + 1);
        }
    }

    fn finish(&mut self, op: &OperationId, result: &OpResult) {
        let action = self.work.ops.remove(op);
        match result {
            OpResult::Prepared { path, tree, copied, .. } => {
                self.work.worktree = Some(path.clone());
                self.work.unfinished_worktree = false;
                self.work.copied.clone_from(copied);
                self.work.head = self.base.commit.clone().map(|commit| (commit, tree.clone()));
            }
            OpResult::Committed { commit, tree, base } => {
                if let Some(base) = base {
                    self.base.commit = Some(base.clone());
                }
                self.work.head = Some((commit.clone(), tree.clone()));
                if self.acceptance.partial && self.station() == Station::Acceptance {
                    self.acceptance.partial_tree = Some(tree.clone());
                }
                if let Some(last) = self.provenance.last_mut() {
                    last.commit = Some(commit.clone());
                }
            }
            OpResult::NothingToCommit if self.acceptance.partial && self.station() == Station::Acceptance => {
                self.acceptance.partial_tree = self.work.head.as_ref().map(|(_, tree)| tree.clone());
            }
            OpResult::Merged { head, tree, base, .. } => {
                self.work.head = Some((head.clone(), tree.clone()));
                self.base.commit = Some(base.clone());
                self.work.conflicted = false;
            }
            OpResult::Conflict { .. } => self.work.conflicted = true,
            OpResult::Removed => match action {
                Some(Action::RemoveWorktree { .. }) => {
                    self.work.worktree = None;
                    self.work.unfinished_worktree = false;
                }
                Some(Action::RemoveCheckpoints { .. }) => self.work.checkpoints_removed = true,
                Some(
                    Action::PrepareWorktree { .. }
                    | Action::Commit { .. }
                    | Action::MergeTarget { .. }
                    | Action::RejectHunks { .. }
                    | Action::TakeOver { .. }
                    | Action::Push { .. }
                    | Action::OpenChange { .. }
                    | Action::CommentIssue { .. },
                )
                | None => {}
            },
            OpResult::Failed { fault } if action.as_ref().is_some_and(Action::cleans) => {
                self.work.cleanup_fault = Some(fault.clone());
            }
            OpResult::TakenOver { .. } => self.work.taken_over = true,
            OpResult::Pushed => self.publication().pushed = true,
            OpResult::ChangeOpened { change } => self.publication().change = Some(change.clone()),
            OpResult::Commented { url } => self.publication().comment = Some(url.clone()),
            OpResult::NothingToCommit
            | OpResult::Reversed
            | OpResult::Blocked { .. }
            | OpResult::TargetMoved
            | OpResult::Failed { .. } => {}
        }
    }

    fn publication(&mut self) -> &mut crate::publish::Publication {
        self.work.publication.get_or_insert_default()
    }

    fn start_session(
        &mut self,
        role: Role,
        entry: &RankEntry,
        index: usize,
        vendor: Vendor,
        session: &SessionKey,
        resume: Option<ResumeId>,
    ) {
        self.crew.sessions.insert(
            role,
            Slot {
                session: session.clone(),
                entry: entry.clone(),
                index,
                vendor,
                resume,
                alive: true,
            },
        );
        if role == Role::Builder && !self.crew.builders.contains(&vendor) {
            self.crew.builders.push(vendor);
        }
        if let Some((switched, from)) = self.crew.switching.take()
            && switched == role
            && from != entry.agent
        {
            self.crew.switched = true;
            self.deviate(Deviation::AgentSwitched {
                role,
                from,
                to: entry.agent.clone(),
            });
        }
    }

    fn prompted(&mut self, prompt: PromptId, role: Role, kind: PromptKind, open: bool, at: Stamp) {
        self.crew.turn = Some(Turn {
            prompt,
            role,
            kind,
            watch: TurnWatch::start(at.mono),
            queued: 0,
            ended: None,
            answer: None,
            started_wall: at.wall,
        });
        self.crew.next_prompt = self.crew.next_prompt.max(prompt.0 + 1);
        *self.crew.turns.entry(self.station()).or_default() += 1;
        self.crew.visit_turns += 1;
        if matches!(kind, PromptKind::Rework | PromptKind::Plan | PromptKind::Handoff) {
            self.review.comment = None;
            if !open {
                self.review.findings = None;
            }
        }
    }

    fn count_runtime(&mut self, prompt: PromptId, at: Stamp) {
        if let Some(turn) = self.crew.turn.as_ref().filter(|t| t.prompt == prompt) {
            let ms = at.wall.saturating_sub(turn.started_wall);
            *self.accounts.role_runtime.entry(turn.role).or_default() += ms;
        }
    }

    fn turn_ended(&mut self, prompt: PromptId, outcome: &TurnOutcome) {
        let Some(turn) = self.crew.turn.as_ref().filter(|t| t.prompt == prompt) else {
            return;
        };
        let role = turn.role;
        if *outcome == TurnOutcome::Succeeded
            && let Some(slot) = self.crew.sessions.get(&role)
        {
            self.provenance.push(Provenance {
                role,
                agent: slot.entry.agent.clone(),
                model: slot.entry.model.clone(),
                vendor: slot.vendor,
                commit: None,
            });
        }
        self.crew.turn = None;
    }

    fn deviate(&mut self, deviation: Deviation) {
        self.deviations.push(deviation);
        order_deviations(&mut self.deviations);
    }
}

/// A share from 0 to 1 in whole percent.
fn percent(share: f64) -> u32 {
    let rounded = (share.clamp(0.0, 1.0) * 100.0).round();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0..=100"
    )]
    let percent = rounded as u32;
    percent
}
