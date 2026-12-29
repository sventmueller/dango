//! The user's commands (E175, E184, E185) and the routing of effect results to their handlers.

use super::ledger::Ledger;
use super::{Cx, Factory, Refused};
use crate::checks;
use crate::criteria::{changed_criteria, criteria_from_lines};
use crate::effect::{Answer, AppEffect, CheckEffect, SessionEffect};
use crate::event::{Event, OrderOptions, Phase};
use crate::evidence::Invalidation;
use crate::ids::{ConfirmationHash, Fingerprint, FrozenDir, HunkId, OrderId};
use crate::input::InputKind;
use crate::options::{OptionChange, OptionProblem, check_change, check_new_order};
use crate::order::Order;
use crate::station::{Condition, FailReason, RiskClass, Role, Station, WaitReason};

impl Factory {
    pub(super) fn command_or_result(&mut self, cx: &mut Cx, kind: InputKind) {
        match kind {
            InputKind::NewOrder { id, order, base, dirty } => self.new_order(cx, id, order, base, dirty),
            InputKind::Approve(id) => self.approve(cx, &id),
            InputKind::CommentSpec(id, text) => self.comment_spec(cx, &id, text),
            InputKind::DiffOpened(id) => {
                if self.ledger.known(cx, &id) {
                    self.ledger.emit(cx, &id, Event::DiffOpened);
                }
            }
            InputKind::Accept {
                order,
                fingerprint,
                rejected,
            } => self.accept(cx, &order, fingerprint, rejected),
            InputKind::KeepBranch {
                order,
                fingerprint,
                rejected,
            } => self.keep_branch(cx, &order, fingerprint, rejected),
            InputKind::Publish {
                order,
                fingerprint,
                rejected,
                texts,
            } => self.publish(cx, &order, fingerprint, rejected, texts),
            InputKind::BackToBuilder(id, text) => self.back_to_builder(cx, &id, text),
            InputKind::ChangeCriteria(id, text) => self.change_criteria(cx, &id, &text),
            InputKind::ChangeOption(id, change) => self.change_option(cx, &id, change),
            InputKind::ByHand(id) => self.by_hand(cx, &id),
            InputKind::BackToLeitstand(id) => self.back_to_leitstand(cx, &id),
            InputKind::Edited(id) => edited(&mut self.ledger, cx, &id),
            InputKind::Abort(id) => self.abort(cx, &id),
            InputKind::Delete(id) => self.ledger.delete(cx, &id),
            InputKind::Resume(id) => self.resume_command(cx, id),
            InputKind::Continue(id) => self.continue_order(cx, &id),
            InputKind::Answer { order, request, text } => self.answer(cx, &order, request, text),
            InputKind::AnswerQuestions { order, answers } => super::plan::answer_questions(self, cx, &order, answers),
            InputKind::ApproveSplit { order, edits } => super::parts::approve_split(self, cx, &order, &edits),
            InputKind::ConfirmGates(hash) => self.confirm_gates(cx, hash),
            InputKind::TakeIssueChange(id) => self.take_issue_change(cx, &id),
            InputKind::ServiceRead { order, read } => self.ledger.service_read(cx, &order, read),
            InputKind::IssueRead { order, body } => self.ledger.issue_read(cx, &order, body),
            InputKind::Session(id, key, event) => self.session_event(cx, &id, &key, event),
            InputKind::SessionStarted {
                order,
                start,
                session,
                resume,
            } => self.session_started(cx, &order, start, session, resume),
            InputKind::SessionFailed {
                order,
                start,
                readiness,
            } => self.session_failed(cx, &order, start, readiness),
            InputKind::Done { order, op, result } => self.done(cx, &order, op, result),
            InputKind::Verified { order, op, reached } => self.verified(cx, &order, op, reached),
            InputKind::Frozen(id, result) => self.frozen(cx, &id, result),
            InputKind::Scanned(id, _, scan) => self.scanned(cx, &id, scan),
            InputKind::Refs(id, changes) => self.refs(cx, &id, changes),
            InputKind::Diff(id, _, changes) => self.diffed(cx, &id, changes),
            InputKind::GateDone {
                order, index, outcome, ..
            } => self.gate_done(cx, &order, index, outcome),
            InputKind::ReviewInput(id, input) => self.review_input(cx, &id, input),
            InputKind::Manifest(id, manifest) => self.manifest(cx, &id, manifest),
            InputKind::Compared(id, _, identical) => self.compared(cx, &id, identical),
            InputKind::Rules(_)
            | InputKind::Agents(_)
            | InputKind::Quota(_)
            | InputKind::Day(_)
            | InputKind::Metrics(_)
            | InputKind::Sleep
            | InputKind::Wake
            | InputKind::Battery(_)
            | InputKind::Windows(_)
            | InputKind::Quit
            | InputKind::Tick
            | InputKind::LogFailed(_) => {}
        }
    }

    fn new_order(
        &mut self,
        cx: &mut Cx,
        id: OrderId,
        order: crate::options::NewOrder,
        base: crate::event::BaseRef,
        dirty: bool,
    ) {
        if self.ledger.orders.contains_key(&id) {
            cx.refuse(Some(&id), Refused::Exists);
            return;
        }
        let stage = self.regime.stage();
        let mut check = check_new_order(&order, &self.regime.for_new_order(), stage, dirty, &self.supply.agents);
        let unagreed =
            |order: &crate::options::NewOrder| order.services.as_ref().is_some_and(|one| one.agreed.is_empty());
        if check.ok() && unagreed(&order) {
            let why = crate::services::NoServices::NotAgreed;
            check.problems.push(OptionProblem::Services { why });
        }
        if !check.ok() {
            cx.refuse(Some(&id), Refused::Sheet { check });
            return;
        }
        let event = Event::Created {
            title: order.title.trim().to_string(),
            goal: order.goal.trim().to_string(),
            criteria: criteria_from_lines(&order.criteria),
            options: OrderOptions {
                risk: order.risk,
                scope: order.scope,
                budget: order.budget,
                casting: order.casting,
                skip_spec_approval: order.skip_spec_approval && !order.rule_proposal,
                issue: order.issue,
                rule_proposal: order.rule_proposal,
                flow: order.flow,
                attachments: order.attachments,
                part: None,
                automation: order.automation,
                services: order.services,
                elsewhere: order.elsewhere,
            },
            base,
            stage,
        };
        if !super::parts::insert_order(self, cx, &id, event) {
            return;
        }
        if self.power.windows {
            self.advance(cx, &id);
        } else {
            self.ledger.pause(cx, &id, crate::station::PauseReason::NoWindow);
        }
    }

    fn approve(&mut self, cx: &mut Cx, id: &OrderId) {
        if self
            .ledger
            .orders
            .get(id)
            .is_some_and(|o| *o.condition() == Condition::Waiting(WaitReason::SplitApproval))
        {
            super::parts::approve_split(self, cx, id, &[]);
            return;
        }
        let waits = |o: &Order| {
            matches!(
                o.condition(),
                Condition::Waiting(WaitReason::SpecApproval | WaitReason::LateSpecApproval)
            )
        };
        if !self.ledger.fitting(cx, id, waits) {
            return;
        }
        let late = self
            .ledger
            .orders
            .get(id)
            .is_some_and(|o| *o.condition() == Condition::Waiting(WaitReason::LateSpecApproval));
        self.ledger
            .emit(cx, id, if late { Event::Acknowledged } else { Event::Approved });
        self.ledger.run(cx, id);
        if late {
            self.review_next(cx, id);
        } else {
            self.advance(cx, id);
        }
    }

    fn comment_spec(&mut self, cx: &mut Cx, id: &OrderId, text: String) {
        if !self.ledger.fitting(cx, id, |o| {
            matches!(
                o.condition(),
                Condition::Waiting(WaitReason::SpecApproval | WaitReason::SplitApproval)
            )
        }) {
            return;
        }
        let role = self.ledger.orders.get(id).map_or(Role::Planner, Order::spec_role);
        self.ledger.emit(cx, id, Event::Commented { role, text });
        self.ledger.run(cx, id);
        self.advance(cx, id);
    }

    fn accept(&mut self, cx: &mut Cx, id: &OrderId, fingerprint: Fingerprint, rejected: Vec<HunkId>) {
        if !self.ledger.acceptable(cx, id, &fingerprint) {
            return;
        }
        let partial = !rejected.is_empty();
        // Logs of earlier builds keep the choice of an acceptance that failed.
        self.ledger.drop_kept_branch(cx, id);
        self.ledger.emit(cx, id, Event::Accepted { fingerprint, rejected });
        self.accepted_on(cx, id, partial);
    }

    /// After G2: on to the take-over, or with hunks rejected first to their reversal and a review of what is left,
    /// which closes the acceptance for exactly that state.
    pub(super) fn accepted_on(&mut self, cx: &mut Cx, id: &OrderId, partial: bool) {
        self.ledger.run(cx, id);
        if partial {
            self.reject_hunks(cx, id);
        } else {
            self.ledger.enter(cx, id, Station::TakeOver);
            self.advance(cx, id);
        }
    }

    /// G2 with the branch kept: the worktree goes, the branch stays, and the order is done without a take-over.
    fn keep_branch(&mut self, cx: &mut Cx, id: &OrderId, fingerprint: Fingerprint, rejected: Vec<HunkId>) {
        if !self.ledger.acceptable(cx, id, &fingerprint) {
            return;
        }
        let partial = !rejected.is_empty();
        self.ledger.emit(cx, id, Event::Accepted { fingerprint, rejected });
        self.ledger.emit(cx, id, Event::BranchKept { dropped: false });
        self.accepted_on(cx, id, partial);
    }

    fn back_to_builder(&mut self, cx: &mut Cx, id: &OrderId, text: String) {
        let fits = |o: &Order| o.reached() >= Station::Build && o.station() != Station::TakeOver;
        if !self.ledger.fitting(cx, id, fits) {
            return;
        }
        self.ledger.stop_work(cx, id);
        self.ledger.emit(
            cx,
            id,
            Event::Commented {
                role: Role::Builder,
                text,
            },
        );
        if self
            .ledger
            .orders
            .get(id)
            .and_then(|o| o.review().evidence())
            .is_some_and(|e| e.invalid().is_none())
        {
            self.ledger.emit(
                cx,
                id,
                Event::Invalidated {
                    why: Invalidation::Tree,
                },
            );
        }
        self.ledger.run(cx, id);
        self.ledger.enter(cx, id, Station::Build);
        self.advance(cx, id);
    }

    fn change_criteria(&mut self, cx: &mut Cx, id: &OrderId, text: &str) {
        if !self
            .ledger
            .fitting(cx, id, |o| o.station() != Station::TakeOver && !o.family().is_parent())
        {
            return;
        }
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        let criteria = changed_criteria(order.criteria(), text);
        self.ledger.emit(cx, id, Event::CriteriaChanged { criteria });
        let comment = "The acceptance criteria changed; check your work against the new list.".to_string();
        self.rework_criteria(cx, id, comment);
    }

    /// After the criteria changed, an order that has built goes back to the builder with `comment`, its evidence void.
    pub(super) fn rework_criteria(&mut self, cx: &mut Cx, id: &OrderId, comment: String) {
        if self.ledger.orders.get(id).is_none_or(|o| o.reached() < Station::Build) {
            return;
        }
        self.ledger.stop_work(cx, id);
        self.ledger.emit(
            cx,
            id,
            Event::Invalidated {
                why: Invalidation::Criteria,
            },
        );
        self.ledger.emit(
            cx,
            id,
            Event::Commented {
                role: Role::Builder,
                text: comment,
            },
        );
        self.ledger.run(cx, id);
        self.ledger.enter(cx, id, Station::Build);
        self.advance(cx, id);
    }

    fn change_option(&mut self, cx: &mut Cx, id: &OrderId, change: OptionChange) {
        if !self.ledger.known(cx, id) {
            return;
        }
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        let budget = matches!(change, OptionChange::Budget(_));
        if budget && order.options().part().is_some() {
            cx.refuse(Some(id), Refused::NotNow);
            return;
        }
        if let Err(refusal) = check_change(
            &change,
            order.reached(),
            &super::parts::Families::of(self).family_spend(id),
        ) {
            cx.refuse(Some(id), Refused::Option { refusal });
            return;
        }
        self.ledger.emit(cx, id, Event::OptionChanged { change });
        let paused = matches!(
            self.ledger.orders.get(id).map(Order::condition),
            Some(Condition::Paused(crate::station::PauseReason::Budget { .. }))
        );
        if budget && paused {
            self.resume(cx, id);
        }
        if budget {
            super::parts::resume_budget_parts(self, cx, id);
        }
    }

    fn by_hand(&mut self, cx: &mut Cx, id: &OrderId) {
        let fits = |o: &Order| {
            matches!(o.station(), Station::Build | Station::Review)
                && !matches!(o.condition(), Condition::Waiting(WaitReason::ByHand))
        };
        if !self.ledger.fitting(cx, id, fits) {
            return;
        }
        self.ledger.stop_work(cx, id);
        self.ledger.emit(cx, id, Event::ByHand);
        self.ledger.wait(cx, id, WaitReason::ByHand);
    }

    /// Hands the station back: mode and sandbox are restored by a new start that resumes the session, the evidence
    /// is void, and the station ends through its gate.
    fn back_to_leitstand(&mut self, cx: &mut Cx, id: &OrderId) {
        if !self
            .ledger
            .fitting(cx, id, |o| *o.condition() == Condition::Waiting(WaitReason::ByHand))
        {
            return;
        }
        self.ledger.emit(cx, id, Event::BackToLeitstand);
        for role in Role::ALL {
            self.ledger.end_session(cx, id, role);
        }
        if self
            .ledger
            .orders
            .get(id)
            .and_then(|o| o.review().evidence())
            .is_some_and(|e| e.invalid().is_none())
        {
            self.ledger.emit(
                cx,
                id,
                Event::Invalidated {
                    why: Invalidation::ByHand,
                },
            );
        }
        self.ledger.run(cx, id);
        if self
            .ledger
            .orders
            .get(id)
            .is_some_and(|o| o.station() != Station::Build)
        {
            self.ledger.enter(cx, id, Station::Build);
        }
        // An order taken by hand before its worktree was ready has no work to look at yet.
        if self.ledger.orders.get(id).is_some_and(|o| o.ground().is_err()) {
            self.ledger.set_phase(cx, id, Phase::Idle);
            return self.advance(cx, id);
        }
        cx.effect(CheckEffect::SnapshotRefs { order: id.clone() });
        self.ledger.after_turn(cx, id);
    }

    fn abort(&mut self, cx: &mut Cx, id: &OrderId) {
        if !self.ledger.fitting(cx, id, |_| true) {
            return;
        }
        self.ledger.stop_work(cx, id);
        self.ledger.set_condition(cx, id, Condition::Aborted);
        self.cleanup_next(cx, id, false);
        super::parts::abort_parts(self, cx, id);
    }

    fn resume_command(&mut self, cx: &mut Cx, id: Option<OrderId>) {
        let ids: Vec<OrderId> = match id {
            Some(id) => {
                if !self
                    .ledger
                    .fitting(cx, &id, |o| matches!(o.condition(), Condition::Paused(_)))
                {
                    return;
                }
                vec![id]
            }
            None => self
                .ledger
                .orders
                .values()
                .filter(|o| !o.finished() && !o.newer() && matches!(o.condition(), Condition::Paused(_)))
                .map(|o| o.id().clone())
                .collect(),
        };
        for id in ids {
            self.resume(cx, &id);
        }
    }

    /// Lets a wait or a failure pass, each where it stopped.
    fn continue_order(&mut self, cx: &mut Cx, id: &OrderId) {
        if !self.ledger.known(cx, id) {
            return;
        }
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        let station = order.station();
        match order.condition().clone() {
            // The turn's work is still there, so only its scan runs again, not another turn.
            Condition::Failed(FailReason::Effect { effect, .. })
                if effect == checks::SECRETS_SCAN && matches!(station, Station::Build | Station::Acceptance) =>
            {
                self.ledger.run(cx, id);
                self.ledger.after_turn(cx, id);
            }
            Condition::Failed(FailReason::Effect { effect, .. }) if effect == checks::DAY_BUDGET => {
                super::day::continue_without_day(self, cx, id);
            }
            Condition::Failed(_) => {
                if station == Station::Acceptance {
                    self.ledger.drop_kept_branch(cx, id);
                }
                self.ledger.run(cx, id);
                self.ledger.enter(cx, id, station);
                self.advance(cx, id);
            }
            Condition::Waiting(reason) => self.continue_wait(cx, id, reason),
            Condition::Aborted if order.cleanup_due() => self.cleanup_next(cx, id, false),
            _ => cx.refuse(Some(id), Refused::NotNow),
        }
    }

    fn continue_wait(&mut self, cx: &mut Cx, id: &OrderId, reason: WaitReason) {
        match reason {
            WaitReason::AgentConfigChanged { .. } | WaitReason::LateSpecApproval => {
                self.ledger.emit(cx, id, Event::Acknowledged);
                self.ledger.run(cx, id);
                self.review_next(cx, id);
            }
            WaitReason::RefsChanged { .. } => {
                self.ledger.run(cx, id);
                self.leave_build(cx, id);
            }
            WaitReason::Unclear => {
                self.ledger.run(cx, id);
                self.unclear_passed(cx, id);
            }
            WaitReason::ReviewRoundsSpent => {
                self.ledger.run(cx, id);
                self.ledger.enter(cx, id, Station::Build);
                self.advance(cx, id);
            }
            WaitReason::CriteriaObjection { .. } => {
                self.ledger.emit(cx, id, Event::ObjectionOverruled);
                let text = "The user keeps the acceptance criteria as they are; carry out the order against them.";
                self.ledger.emit(
                    cx,
                    id,
                    Event::Commented {
                        role: Role::Builder,
                        text: text.to_string(),
                    },
                );
                self.ledger.run(cx, id);
                self.ledger.set_phase(cx, id, Phase::Idle);
                self.advance(cx, id);
            }
            WaitReason::CancelledTurn
            | WaitReason::NoAgent
            | WaitReason::NoReviewer
            | WaitReason::TakeOverBlocked { .. } => {
                self.ledger.run(cx, id);
                self.ledger.set_phase(cx, id, Phase::Idle);
                self.advance(cx, id);
            }
            WaitReason::Clarification { .. } => super::plan::answer_questions(self, cx, id, Vec::new()),
            WaitReason::PredecessorStopped { order, .. } => super::parts::drop_predecessor(self, cx, id, order),
            WaitReason::SpecApproval
            | WaitReason::SplitApproval
            | WaitReason::Acceptance
            | WaitReason::Question { .. }
            | WaitReason::GateCommandsChanged
            | WaitReason::NoGatePlan
            | WaitReason::ByHand => cx.refuse(Some(id), Refused::NotNow),
        }
    }

    fn answer(&mut self, cx: &mut Cx, id: &OrderId, request: crate::ids::RequestId, text: String) {
        let fits =
            |o: &Order| o.request() == Some(&request) && *o.condition() != Condition::Waiting(WaitReason::ByHand);
        if !self.ledger.fitting(cx, id, fits) {
            return;
        }
        let session = self
            .ledger
            .orders
            .get(id)
            .and_then(|o| o.crew().turn())
            .and_then(|t| self.ledger.orders.get(id).and_then(|o| o.crew().session(t.role())))
            .map(|s| s.session().clone());
        if let Some(session) = session {
            cx.effect(SessionEffect::AnswerRequest {
                order: id.clone(),
                session,
                request: request.clone(),
                answer: Answer::Text(text),
            });
        }
        self.answered_by_user(cx, id, request);
    }

    fn answered_by_user(&mut self, cx: &mut Cx, id: &OrderId, request: crate::ids::RequestId) {
        self.ledger.emit(cx, id, Event::Answered { request });
        if self.ledger.asks_next(cx, id) {
            return;
        }
        self.ledger.run(cx, id);
        let prompt = self
            .ledger
            .orders
            .get(id)
            .and_then(|o| o.crew().turn())
            .map(crate::order::Turn::prompt);
        match prompt {
            Some(prompt) => self.ledger.set_phase(cx, id, Phase::Turn { prompt }),
            None => self.advance(cx, id),
        }
    }

    fn confirm_gates(&mut self, cx: &mut Cx, hash: ConfirmationHash) {
        if !self.regime.confirm_gates(&hash) {
            cx.refuse(None, Refused::StaleConfirmation);
            return;
        }
        cx.effect(AppEffect::Confirm { hash });
        self.retry_waiting(cx, |r| matches!(r, WaitReason::GateCommandsChanged));
    }

    fn frozen(&mut self, cx: &mut Cx, id: &OrderId, result: Result<FrozenDir, checks::Cause>) {
        if self.ledger.orders.get(id).map(Order::phase) != Some(Phase::Freezing) {
            return;
        }
        match result {
            Ok(dir) => {
                self.ledger.emit(cx, id, Event::Frozen { dir });
                self.ledger.set_phase(cx, id, Phase::Idle);
                self.advance(cx, id);
            }
            Err(why) => self.ledger.not_run(cx, id, checks::FREEZE, why.fault()),
        }
    }

    /// The ref watch after a turn: the order's own branch moved anywhere but to the commit the factory made lets the
    /// order wait; other branches, tags and the like move with the user's and other orders' work.
    fn refs(&mut self, cx: &mut Cx, id: &OrderId, changes: Result<Vec<crate::input::RefChange>, checks::Cause>) {
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        if order.phase() != Phase::Refs {
            return;
        }
        let changes = match changes {
            Ok(changes) => changes,
            Err(why) => return self.ledger.not_run(cx, id, checks::REF_WATCH, why.fault()),
        };
        let own = order.work().head().map(|(commit, _)| commit.clone());
        let branch = format!("refs/heads/{}", id.branch());
        let unexplained: Vec<String> = changes
            .into_iter()
            .filter(|c| !c.by_dango)
            .filter(|c| c.name == branch && c.after != own)
            .map(|c| c.name)
            .collect();
        if unexplained.is_empty() {
            self.ledger.set_phase(cx, id, Phase::Idle);
            self.leave_build(cx, id);
        } else {
            self.ledger.wait(cx, id, WaitReason::RefsChanged { refs: unexplained });
        }
    }
}

impl Ledger {
    /// Notes what the agent of order `id` read, for an order that has services.
    fn service_read(&mut self, cx: &mut Cx, id: &OrderId, read: crate::services::ServiceRead) {
        let reads = |order: &Order| order.options().services.is_some();
        if self.orders.get(id).is_some_and(reads) {
            self.emit(cx, id, Event::ServiceRead { read });
        }
    }

    /// Whether order `id` exists; refuses the command if not.
    pub(super) fn known(&self, cx: &mut Cx, id: &OrderId) -> bool {
        let known = self.orders.contains_key(id);
        if !known {
            cx.refuse(Some(id), Refused::UnknownOrder);
        }
        known
    }

    /// The order if it exists and `fits` it; refuses the command otherwise.
    pub(super) fn fitting(&self, cx: &mut Cx, id: &OrderId, fits: impl Fn(&Order) -> bool) -> bool {
        if !self.known(cx, id) {
            return false;
        }
        let ok = self.orders.get(id).is_some_and(|o| !o.finished() && fits(o));
        if !ok {
            cx.refuse(Some(id), Refused::NotNow);
        }
        ok
    }

    /// Voids the choice of keeping or publishing the branch that was made with a partial acceptance that failed.
    fn drop_kept_branch(&mut self, cx: &mut Cx, id: &OrderId) {
        if self.orders.get(id).is_some_and(|o| o.work().branch_kept()) {
            self.emit(cx, id, Event::BranchKept { dropped: true });
        }
    }

    /// Whether G2 may be given now for the evidence of `fingerprint`; refuses it if not.
    pub(super) fn acceptable(&self, cx: &mut Cx, id: &OrderId, fingerprint: &Fingerprint) -> bool {
        if !self.fitting(cx, id, |o| *o.condition() == Condition::Waiting(WaitReason::Acceptance)) {
            return false;
        }
        let Some(order) = self.orders.get(id) else { return false };
        let current = order
            .review()
            .evidence()
            .filter(|e| e.invalid().is_none())
            .map(crate::evidence::Evidence::fingerprint);
        if current != Some(fingerprint) {
            cx.refuse(Some(id), Refused::StaleEvidence);
            return false;
        }
        if order.risk() == RiskClass::High && !order.review().diff_opened() {
            cx.refuse(Some(id), Refused::OpenDiffFirst);
            return false;
        }
        true
    }

    /// Takes the finished order out of the factory once its cleanup ended and its log is on disk, so a failed write
    /// can no longer bring it back.
    pub(super) fn delete(&mut self, cx: &mut Cx, id: &OrderId) {
        if !self.known(cx, id) {
            return;
        }
        let deletable = self
            .orders
            .get(id)
            .is_some_and(|o| o.finished() && o.phase() == Phase::Idle && !o.work().left_behind())
            && !self.unlogged.contains_key(id);
        if !deletable {
            cx.refuse(Some(id), Refused::NotNow);
            return;
        }
        self.orders.remove(id);
        self.scratch.remove(id);
        cx.effect(AppEffect::DeleteOrder { order: id.clone() });
    }
}

/// The user's edit in the review is an intervention whose state the factory commits and reviews again; the review's
/// invalidation follows the commit.
fn edited(ledger: &mut Ledger, cx: &mut Cx, id: &OrderId) {
    if !ledger.fitting(cx, id, |o| *o.condition() == Condition::Waiting(WaitReason::Acceptance)) {
        return;
    }
    ledger.emit(cx, id, Event::Intervened { role: Role::Builder });
    ledger.run(cx, id);
    ledger.enter(cx, id, Station::Build);
    cx.effect(CheckEffect::SnapshotRefs { order: id.clone() });
    ledger.after_turn(cx, id);
}
