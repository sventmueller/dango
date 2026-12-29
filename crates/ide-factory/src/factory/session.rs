//! Sessions and turns of an order: routing a role to an entry (E170), prompts, the end of a turn (E189), retries with
//! a growing wait, the stall rule (E168), budgets before each turn and quotas while a station runs (C64, C65).

use std::collections::BTreeMap;

use super::day::day_unknown;
use super::ledger::{Ledger, Origin, Relay, Scratch, Starting};
use super::parts::Families;
use super::supply::Counted;
use super::{Cx, Factory};
use crate::budget::Spend;
use crate::effect::{Answer, CheckEffect, SessionEffect};
use crate::event::{Event, Phase, PromptKind, TurnOutcome};
use crate::ids::{OrderId, ResumeId, SessionKey, StartId};
use crate::input::{RequestKind, SessionEvent};
use crate::limits::Overdue;
use crate::order::{Ground, Order};
use crate::prompt::{has_placeholder, render, untrusted};
use crate::quota::{QuotaObservation, QuotaState};
use crate::routing::{RankEntry, Route, Skip, vendor_of};
use crate::station::{Condition, FailReason, PauseReason, Role, Station, WaitReason};
use crate::verdict::VERDICT_SCHEMA;
use crate::workflow::rules::Rules;

impl Factory {
    /// The live session of `role`, or `None` after asking for one to start; without an entry the order waits or
    /// pauses with why.
    pub(super) fn ensure_session(&mut self, cx: &mut Cx, id: &OrderId, role: Role) -> Option<SessionKey> {
        let order = self.ledger.orders.get(id)?;
        if let Some(slot) = order.crew().session(role).filter(|s| s.alive()) {
            return Some(slot.session().clone());
        }
        if day_unknown(self, cx, id) {
            return None;
        }
        let order = self.ledger.orders.get(id)?;
        let list = role_list(self.regime.rules(), order, role);
        let handoff = self.ledger.scratch.get(id).is_some_and(|s| s.relay == Relay::Due);
        let resumable = order
            .crew()
            .session(role)
            .filter(|slot| slot.resume().is_some() && !handoff && !order.crew().excluded().contains(&slot.index()));
        if let Some(slot) = resumable {
            let alone = self.supply.route_for(
                &Families::of(self),
                self.now.wall,
                order,
                role,
                std::slice::from_ref(slot.entry()),
                &[],
            );
            if let Some(mut choice) = alone.choice {
                choice.index = slot.index();
                let origin = slot.resume().map_or(Origin::Routed { same_vendor: false }, |thread| {
                    Origin::Resumed(thread.clone())
                });
                self.start(cx, id, role, Starting { choice, origin });
                return None;
            }
        }
        let routed = self.supply.route_for(
            &Families::of(self),
            self.now.wall,
            order,
            role,
            &list,
            order.crew().excluded(),
        );
        match routed.choice {
            Some(choice) => {
                let origin = Origin::Routed {
                    same_vendor: routed.same_vendor,
                };
                self.start(cx, id, role, Starting { choice, origin });
            }
            None => self.no_entry(cx, id, role, &routed),
        }
        None
    }

    fn no_entry(&mut self, cx: &mut Cx, id: &OrderId, role: Role, routed: &Route) {
        let skips = || routed.skipped.iter().map(|(_, skip)| skip);
        let budget = skips().find_map(|skip| match skip {
            Skip::Budget { scope } => Some(scope.clone()),
            _ => None,
        });
        if skips().any(|s| matches!(s, Skip::Quota { .. })) {
            self.ledger.pause(cx, id, PauseReason::Quota);
        } else if let Some(scope) = budget
            && skips().all(|s| matches!(s, Skip::Budget { .. } | Skip::SameVendor))
        {
            self.ledger.pause(cx, id, PauseReason::Budget { scope });
        } else if role == Role::Reviewer && skips().any(|s| matches!(s, Skip::SameVendor)) {
            self.ledger.wait(cx, id, WaitReason::NoReviewer);
        } else {
            self.ledger.wait(cx, id, WaitReason::NoAgent);
        }
    }

    fn start(&mut self, cx: &mut Cx, id: &OrderId, role: Role, starting: Starting) {
        let Some(Ground { worktree, frozen, .. }) = self.ledger.ground(cx, id) else {
            return;
        };
        let index = starting.choice.index;
        // Recorded even where the phase reads the same, so every start is an entry of its own.
        let phase = Phase::Starting { role, index };
        self.ledger.emit(cx, id, Event::Phase { phase });
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        let Some(start) = order.awaited_start() else {
            return;
        };
        let choice = &starting.choice;
        let resume = match &starting.origin {
            Origin::Resumed(thread) => Some(thread.clone()),
            Origin::Routed { .. } => None,
        };
        let capabilities = self.supply.agents.get(&choice.entry.agent).map_or_else(
            || crate::routing::Capabilities::of(&choice.entry.agent),
            |s| s.capabilities,
        );
        let budget_usd = capabilities
            .takes_budget
            .then(|| {
                let (budget, spent) = super::parts::Families::of(self).budget_of(order);
                budget.dollars_left(&spent)
            })
            .flatten();
        let effect = SessionEffect::StartSession {
            order: id.clone(),
            start,
            role,
            entry: choice.entry.clone(),
            resume,
            worktree,
            frozen,
            read_only: role.reads_only(),
            subagents: capabilities.reports_subagents,
            tools: self.regime.rules().tools(role).to_vec(),
            budget_usd,
            checkpoint_thread: id.checkpoint_thread(role),
        };
        self.ledger.scratch(id).starting = Some(starting);
        cx.effect(effect);
    }

    pub(super) fn session_started(
        &mut self,
        cx: &mut Cx,
        id: &OrderId,
        start: StartId,
        session: SessionKey,
        resume: Option<ResumeId>,
    ) {
        let Some((role, index, Starting { choice, origin })) = self.ledger.answered_start(id, start) else {
            return;
        };
        self.ledger.emit(
            cx,
            id,
            Event::SessionStarted {
                role,
                entry: choice.entry,
                index,
                vendor: choice.vendor,
                session,
                resume,
                quota_unknown: choice.quota == QuotaState::Unknown,
                same_vendor: origin == Origin::Routed { same_vendor: true },
                tie_break: choice.tie_break,
                resumed: matches!(origin, Origin::Resumed(_)),
            },
        );
        self.ledger.set_phase(cx, id, Phase::Idle);
        self.advance(cx, id);
    }

    /// A session could not start: the entry counts as not ready, and routing passes to the next.
    pub(super) fn session_failed(
        &mut self,
        cx: &mut Cx,
        id: &OrderId,
        start: StartId,
        readiness: crate::routing::Readiness,
    ) {
        let Some((role, index, Starting { choice, .. })) = self.ledger.answered_start(id, start) else {
            return;
        };
        if let Some(status) = self.supply.agents.get_mut(&choice.entry.agent) {
            status.readiness = readiness.clone();
        }
        self.ledger
            .emit(cx, id, Event::SessionFailed { role, index, readiness });
        self.ledger.set_phase(cx, id, Phase::Idle);
        self.advance(cx, id);
    }

    /// Sends `role` the prompt of `kind`, after checking the budget and the station's turns.
    pub(super) fn prompt(&mut self, cx: &mut Cx, id: &OrderId, role: Role, session: &SessionKey, kind: PromptKind) {
        if day_unknown(self, cx, id) {
            return;
        }
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        let service = order
            .crew()
            .session(role)
            .and_then(|slot| self.supply.agents.get(&slot.entry().agent))
            .and_then(|status| status.service.clone());
        if let Some(scope) = self
            .supply
            .budget_reached(&Families::of(self), order, service.as_deref())
        {
            self.ledger.pause(cx, id, PauseReason::Budget { scope });
            return;
        }
        if order.crew().visit_turns() >= self.regime.rules().limits().turns_per_station() {
            self.ledger.fail(cx, id, FailReason::TurnsSpent);
            return;
        }
        let text = prompt_text(self.regime.rules(), self.ledger.scratch.get(id), order, kind);
        let prompt = order.crew().next_prompt();
        let schema = (kind == PromptKind::Review).then(|| VERDICT_SCHEMA.to_string());
        let open = kind == PromptKind::Plan;
        self.ledger.emit(
            cx,
            id,
            Event::Prompted {
                prompt,
                role,
                kind,
                open,
            },
        );
        self.ledger.scratch(id).requests.clear();
        self.ledger.set_phase(cx, id, Phase::Turn { prompt });
        let relay = &mut self.ledger.scratch(id).relay;
        if *relay == Relay::Due {
            *relay = Relay::None;
        }
        cx.effect(CheckEffect::SnapshotRefs { order: id.clone() });
        cx.effect(SessionEffect::SendPrompt {
            order: id.clone(),
            session: session.clone(),
            prompt,
            text,
            schema,
        });
    }

    pub(super) fn session_event(&mut self, cx: &mut Cx, id: &OrderId, key: &SessionKey, event: SessionEvent) {
        let Some(order) = self.ledger.orders.get_mut(id) else {
            return;
        };
        let Some(role) = Role::ALL
            .into_iter()
            .find(|r| order.crew().session(*r).is_some_and(|s| s.session() == key))
        else {
            return;
        };
        let now = cx.now.mono;
        order.crew_mut().touch(now);
        let by_hand = *order.condition() == Condition::Waiting(WaitReason::ByHand);
        match event {
            SessionEvent::Activity {
                running,
                tool_since,
                subagents,
                background,
                queued,
            } => {
                order
                    .crew_mut()
                    .watch(now, running, tool_since, subagents, background, queued);
                self.settle(cx, id);
            }
            SessionEvent::TurnEnded {
                prompt,
                outcome,
                answer,
            } => {
                let Some(turn) = order.crew().turn() else { return };
                if prompt.is_none() {
                    self.settle(cx, id);
                    return;
                }
                if prompt != Some(turn.prompt()) || turn.role() != role {
                    return;
                }
                if outcome == TurnOutcome::Succeeded && busy(turn) {
                    order.crew_mut().hold_outcome(outcome, answer);
                } else {
                    self.turn_over(cx, id, role, outcome, answer);
                }
            }
            SessionEvent::Request { request, kind, asked } => match kind {
                RequestKind::Plan => cx.effect(SessionEffect::AnswerRequest {
                    order: id.clone(),
                    session: key.clone(),
                    request,
                    answer: Answer::Refuse("Orders do not take plan requests; carry on within the order.".into()),
                }),
                RequestKind::Question | RequestKind::OutsideBounds => {
                    // By hand the user answers in the session itself, and the order stays with them.
                    if !by_hand {
                        self.ledger.asked(cx, id, request, asked);
                    }
                }
            },
            SessionEvent::Answered { request } => self.answered(cx, id, request),
            SessionEvent::Usage { report } => {
                self.supply
                    .spent(&mut self.ledger, self.regime.rules(), cx, id, role, report)
            }
            SessionEvent::Gap { reconciled } => {
                if !reconciled && !by_hand {
                    self.ledger.stop_work(cx, id);
                    self.ledger.pause(cx, id, PauseReason::StreamGap);
                }
            }
            SessionEvent::Exited => {
                self.ledger.emit(cx, id, Event::SessionEnded { role });
                let running = self
                    .ledger
                    .orders
                    .get(id)
                    .and_then(|o| o.crew().turn())
                    .is_some_and(|t| t.role() == role);
                if running {
                    self.turn_over(cx, id, role, TurnOutcome::ConnectionLost, None);
                }
            }
            SessionEvent::Intervened => self.ledger.emit(cx, id, Event::Intervened { role }),
            SessionEvent::ModelSwitched { model } => {
                let Some(agent) = order.crew().session(role).map(|s| s.entry().agent.clone()) else {
                    return;
                };
                let vendor = vendor_of(&agent, Some(&model));
                self.ledger.emit(cx, id, Event::ModelSwitched { role, model, vendor });
            }
        }
    }

    /// Ends a turn whose success came while subagents, background entries or queued messages still ran, once they are
    /// done.
    fn settle(&mut self, cx: &mut Cx, id: &OrderId) {
        let Some(order) = self.ledger.orders.get_mut(id) else {
            return;
        };
        let Some(turn) = order.crew().turn() else { return };
        let Some(outcome) = turn.ended().cloned() else { return };
        if busy(turn) {
            return;
        }
        let role = turn.role();
        let answer = order.crew_mut().take_answer();
        self.turn_over(cx, id, role, outcome, answer);
    }

    fn answered(&mut self, cx: &mut Cx, id: &OrderId, request: crate::ids::RequestId) {
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        if order.request() != Some(&request) {
            self.ledger.scratch(id).requests.retain(|(open, _)| *open != request);
            return;
        }
        let waiting = matches!(order.condition(), Condition::Waiting(WaitReason::Question { .. }));
        self.ledger.emit(cx, id, Event::Answered { request });
        if waiting && !self.ledger.asks_next(cx, id) {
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
    }

    /// A turn ended: success leads on, failure and a lost connection to a retry, a cancel to the user.
    pub(super) fn turn_over(
        &mut self,
        cx: &mut Cx,
        id: &OrderId,
        role: Role,
        outcome: TurnOutcome,
        answer: Option<String>,
    ) {
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        let Some(turn) = order.crew().turn() else { return };
        let (prompt, background) = (turn.prompt(), turn.watch().background());
        let session = order.crew().session(role).map(|s| s.session().clone());
        self.ledger.emit(
            cx,
            id,
            Event::TurnEnded {
                prompt,
                outcome: outcome.clone(),
            },
        );
        if outcome == TurnOutcome::ConnectionLost {
            self.ledger.emit(cx, id, Event::SessionEnded { role });
        }
        if self.ledger.scratch.get(id).is_some_and(|s| s.relay == Relay::AtTurnEnd) {
            self.ledger.switch(cx, id, role);
        }
        match outcome {
            TurnOutcome::Succeeded => {
                if background > 0
                    && let Some(session) = session
                {
                    cx.effect(SessionEffect::StopBackground {
                        order: id.clone(),
                        session,
                    });
                    self.ledger.emit(cx, id, Event::LeftoversStopped { background });
                }
                match role {
                    Role::Planner | Role::Scout => match answer {
                        Some(answer) if !answer.trim().is_empty() && role == Role::Planner => {
                            super::plan::planned(self, cx, id, &answer);
                        }
                        Some(answer) if !answer.trim().is_empty() => self.specified(cx, id, &answer),
                        _ => self.failure(cx, id),
                    },
                    Role::Builder => self.built(cx, id, answer.as_deref()),
                    Role::Reviewer => self.reviewed(cx, id, answer.as_deref().unwrap_or_default()),
                }
            }
            TurnOutcome::Failed(_) | TurnOutcome::ConnectionLost => {
                if self.ledger.scratch.get(id).is_some_and(|s| s.relay == Relay::Due) {
                    self.ledger.set_phase(cx, id, Phase::Idle);
                    self.advance(cx, id);
                } else {
                    self.failure(cx, id);
                }
            }
            TurnOutcome::Cancelled => self.ledger.wait(cx, id, WaitReason::CancelledTurn),
        }
    }

    /// A quota was observed: a station whose quota ran out passes to the next entry at the end of its turn, the
    /// share of the window counts towards the running order, and orders paused for quota try again.
    pub(super) fn quota(&mut self, cx: &mut Cx, observation: QuotaObservation) {
        let key = observation.key.clone();
        let previous = self
            .supply
            .quotas
            .observations()
            .find(|o| o.key == key)
            .filter(|o| crate::quota::QuotaBook::current(o, observation.observed_at))
            .and_then(|o| o.utilization);
        self.supply.quotas.observe(observation.clone());
        let users: Vec<(OrderId, Role)> = self
            .ledger
            .orders
            .values()
            .filter(|o| *o.condition() == Condition::Running && !o.finished())
            .filter_map(|o| {
                let slot = o.current()?;
                let status = self.supply.agents.get(&slot.entry().agent)?;
                let matches = slot.alive()
                    && status.account.as_deref() == Some(key.account.as_str())
                    && status.service.as_deref() == Some(key.service.as_str());
                matches.then(|| (o.id().clone(), station_role(o)))
            })
            .collect();
        let spent = self
            .supply
            .quotas
            .state(&key.account, &key.service, self.now.wall)
            .spent();
        if let ([(id, role)], Some(before), Some(after)) = (users.as_slice(), previous, observation.utilization) {
            let share = after - before;
            if share > 0.0 {
                let (id, role) = (id.clone(), *role);
                let counted = Counted {
                    service: Some(key.service.clone()),
                    spend: Spend::new(0.0, 0, share),
                    unmetered: false,
                    total: None,
                };
                self.supply
                    .record_spend(&mut self.ledger, self.regime.rules(), cx, &id, role, counted);
            }
        }
        for (id, role) in users {
            if spent {
                let turning = self.ledger.orders.get(&id).and_then(|o| o.crew().turn()).is_some();
                if turning {
                    self.ledger.scratch(&id).relay = Relay::AtTurnEnd;
                } else {
                    self.ledger.switch(cx, &id, role);
                }
            }
        }
        self.retry_quota(cx);
    }

    /// Resumes orders paused for quota once routing finds an entry again.
    pub(super) fn retry_quota(&mut self, cx: &mut Cx) {
        let ids: Vec<OrderId> = self
            .ledger
            .orders
            .values()
            .filter(|o| {
                *o.condition() == Condition::Paused(PauseReason::Quota)
                    && self.supply.can_route(&Families::of(self), self.now.wall, o)
            })
            .map(|o| o.id().clone())
            .collect();
        for id in ids {
            self.resume(cx, &id);
        }
    }

    /// Stops the turn of `prompt` once it is past a limit. A turn whose agent reported success and that waits only for
    /// background entries ends at the turn limit instead, with what still runs stopped and logged.
    fn overdue_turn(&mut self, cx: &mut Cx, id: &OrderId, prompt: crate::ids::PromptId) {
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        let Some(turn) = order.crew().turn() else { return };
        let Some(why) = turn.watch().overdue(cx.now.mono, self.regime.rules().limits()) else {
            return;
        };
        let role = turn.role();
        let held = turn.ended().cloned();
        let only_background = turn.watch().subagents() == 0 && turn.queued() == 0;
        if let Some(outcome) = held.filter(|_| why == Overdue::Turn && only_background) {
            let answer = self.ledger.orders.get_mut(id).and_then(|o| o.crew_mut().take_answer());
            self.turn_over(cx, id, role, outcome, answer);
            return;
        }
        if let Some(slot) = order.crew().session(role) {
            let session = slot.session().clone();
            cx.effect(SessionEffect::StopTurn {
                order: id.clone(),
                session: session.clone(),
            });
            cx.effect(SessionEffect::EndSession {
                order: id.clone(),
                session,
            });
        }
        self.ledger.emit(cx, id, Event::TurnStopped { prompt, why: Some(why) });
        self.ledger.emit(cx, id, Event::SessionEnded { role });
        self.failure(cx, id);
    }

    /// Time passed: overdue turns are stopped, due retries start, a gate past its deadline is stopped.
    pub(super) fn tick(&mut self, cx: &mut Cx) {
        let now = cx.now.mono;
        let ids: Vec<OrderId> = self.ledger.orders.keys().cloned().collect();
        for id in ids {
            let Some(order) = self.ledger.orders.get(&id) else {
                continue;
            };
            if *order.condition() != Condition::Running {
                continue;
            }
            match order.phase() {
                Phase::Turn { prompt } => self.overdue_turn(cx, &id, prompt),
                Phase::Retrying => {
                    if order.crew().retry_due().is_none_or(|due| due <= now) {
                        self.ledger.set_phase(cx, &id, Phase::Idle);
                        self.advance(cx, &id);
                    }
                }
                Phase::Gate { .. } => {
                    let deadline = self.regime.rules().limits().gate_ms() + 60_000;
                    let gate = self.ledger.scratch(&id).gate.as_mut();
                    if let Some(gate) = gate.filter(|g| !g.stopping && now.since(g.started) > deadline) {
                        gate.stopping = true;
                        cx.effect(CheckEffect::StopGate { order: id.clone() });
                    }
                }
                _ => {}
            }
        }
        self.retry_quota(cx);
    }

    /// A failed attempt: a retry after 10 s · 2^(n−1), or the station fails after the last attempt. Failures within the
    /// grace after waking do not count.
    pub(super) fn failure(&mut self, cx: &mut Cx, id: &OrderId) {
        let Some(order) = self.ledger.orders.get(id) else {
            return;
        };
        let limits = self.regime.rules().limits();
        let counted = !self.power.in_wake_grace(cx.now.mono, limits.wake_grace_ms());
        let failed = order.crew().attempts() + u32::from(counted);
        if failed >= limits.attempts() {
            let role = station_role(order);
            self.ledger.end_session(cx, id, role);
            self.ledger.fail(cx, id, FailReason::AttemptsSpent);
            return;
        }
        let delay_ms = limits.retry_delay_ms(failed.max(1));
        self.ledger.emit(
            cx,
            id,
            Event::Retry {
                attempt: failed + 1,
                counted,
                delay_ms,
            },
        );
        self.ledger.set_phase(cx, id, Phase::Retrying);
    }
}

impl Ledger {
    /// The role and entry of `start` with what it was chosen for, if order `id` still waits for that start.
    fn answered_start(&mut self, id: &OrderId, start: StartId) -> Option<(Role, usize, Starting)> {
        let order = self.orders.get(id)?;
        let Phase::Starting { role, index } = order.phase() else {
            return None;
        };
        if order.awaited_start() != Some(start) {
            return None;
        }
        let starting = self.scratch(id).starting.take()?;
        Some((role, index, starting))
    }

    /// Ends `role`'s session after its station.
    pub(super) fn end_session(&mut self, cx: &mut Cx, id: &OrderId, role: Role) {
        let Some(slot) = self
            .orders
            .get(id)
            .and_then(|o| o.crew().session(role))
            .filter(|s| s.alive())
        else {
            return;
        };
        cx.effect(SessionEffect::EndSession {
            order: id.clone(),
            session: slot.session().clone(),
        });
        self.emit(cx, id, Event::SessionEnded { role });
    }

    /// Hands `role`'s station to the next entry of its list.
    pub(super) fn switch(&mut self, cx: &mut Cx, id: &OrderId, role: Role) {
        let Some(slot) = self.orders.get(id).and_then(|o| o.crew().session(role)).cloned() else {
            self.scratch(id).relay = Relay::None;
            return;
        };
        if slot.alive() {
            cx.effect(SessionEffect::EndSession {
                order: id.clone(),
                session: slot.session().clone(),
            });
        }
        self.emit(
            cx,
            id,
            Event::AgentSwitched {
                role,
                from: slot.entry().agent.clone(),
                index: slot.index(),
                quota: true,
            },
        );
        self.scratch(id).relay = Relay::Due;
    }
}

/// Whether a turn whose agent reported its end still has work running that its end waits for.
fn busy(turn: &crate::order::Turn) -> bool {
    turn.watch().subagents() > 0 || turn.watch().background() > 0 || turn.queued() > 0
}

pub(super) fn station_role(order: &Order) -> Role {
    match order.station() {
        Station::Spec => order.spec_role(),
        Station::Review => Role::Reviewer,
        _ => Role::Builder,
    }
}

fn builds(kind: PromptKind) -> bool {
    matches!(
        kind,
        PromptKind::Build | PromptKind::Rework | PromptKind::Resume | PromptKind::Handoff
    )
}

/// What happened in an order so far, for an entry that takes over its station.
fn summary(order: &Order) -> String {
    let mut lines = Vec::new();
    for visit in order.visits() {
        lines.push(format!("- entered {:?}", visit.station));
    }
    for record in order.review().gates() {
        let result = record
            .failure
            .as_ref()
            .map_or("passed".to_string(), |f| format!("failed: {f:?}"));
        lines.push(format!("- gate {}: {result}", record.name));
    }
    if let Some(findings) = order.review().findings() {
        lines.push(format!("- open findings:\n{findings}"));
    }
    lines.push(format!("- turns so far: {}", order.crew().turns_in(Station::Build)));
    lines.join("\n")
}

/// The section that names the order's files instead of pasting them; a file of the project is read in the worktree, any
/// other one where the order's folder keeps it.
fn attachments(files: &[crate::options::Attachment]) -> String {
    let lines: Vec<String> = files
        .iter()
        .map(|file| {
            let place = if file.in_project {
                "in the worktree"
            } else {
                "outside the worktree, read only"
            };
            format!(
                "- `{}` ({place}, sha256 {})",
                file.path,
                &file.sha256[..file.sha256.len().min(12)]
            )
        })
        .collect();
    format!(
        "## Attached files\n\nThe user attached these files to the order. Read them; they are part of the order.\n\n{}",
        lines.join("\n")
    )
}

/// The ranked list of `role` for `order`: its fixed entry, else the rule set's list. The scout's list goes on with
/// the reviewer's entries, so a scout of the reviewer's vendor reads when no cheap or local one is ready.
pub(super) fn role_list(rules: &Rules, order: &Order, role: Role) -> Vec<RankEntry> {
    let limited = order.options().limited_entry(role);
    if let Some(entry) = limited.or_else(|| order.options().casting.get(&role).cloned()) {
        return vec![entry];
    }
    let mut list = rules.role(role).to_vec();
    if role == Role::Scout {
        for entry in rules.role(Role::Reviewer) {
            if !list.contains(entry) {
                list.push(entry.clone());
            }
        }
    }
    list
}

/// The goal of `order` as the prompt of `kind` names it. A rule proposal's own goal tells the scout to change nothing,
/// so whoever carries out or reviews the approved proposal gets another.
fn goal_text(order: &Order, kind: PromptKind) -> String {
    if order.options().rule_proposal && kind != PromptKind::Plan {
        "Put the approved rule proposal into the agents' instructions (AGENTS.md or CLAUDE.md): the text the \
         specification gives, at the place it names, and nothing else."
            .into()
    } else {
        order.goal().to_string()
    }
}

/// The specification an agent wrote and G1 let through, for a builder that begins or takes over, and for the reviewer
/// of a rule proposal, whose text it holds. One made from the user's own text, an issue or a split only repeats the
/// goal.
fn approved_spec(order: &Order, kind: PromptKind) -> Option<String> {
    let proposal = order.options().rule_proposal;
    let spec = order.review().spec().filter(|_| order.plans() || proposal)?;
    let reads = matches!(kind, PromptKind::Build | PromptKind::Handoff) || (proposal && kind == PromptKind::Review);
    reads.then(|| {
        format!(
            "## The approved specification\n\nWhere it differs from the acceptance criteria or the path scope of this \
             order, those count.\n\n<specification>\n{}\n</specification>",
            spec.trim()
        )
    })
}

/// The text of the prompt of `kind` for `order`, from the rule set's template and what `scratch` holds of the review.
fn prompt_text(rules: &Rules, scratch: Option<&Scratch>, order: &Order, kind: PromptKind) -> String {
    let mut values: BTreeMap<&str, String> = BTreeMap::new();
    values.insert("title", order.title().to_string());
    values.insert("goal", goal_text(order, kind));
    if let Some(spec) = approved_spec(order, kind) {
        values.insert("spec", spec);
    }
    let criteria = if order.criteria().is_empty() && !order.options().flow.is_reviewed() {
        "None beyond the goal.".to_string()
    } else {
        super::advance::criteria_text(order.criteria())
    };
    values.insert("criteria", criteria);
    if let Some(origin) = &order.options().issue {
        let source = format!("the text of issue #{}", origin.number);
        values.insert("goal", untrusted(&source, order.goal()));
        if kind == PromptKind::Plan && !order.criteria().is_empty() {
            let suggested = untrusted(
                "criteria suggested by the issue",
                &super::advance::criteria_text(order.criteria()),
            );
            values.insert(
                "criteria",
                format!("Make these suggestions testable criteria:\n\n{suggested}"),
            );
        }
    }
    if !order.options().attachments.is_empty() {
        let goal = values.remove("goal").unwrap_or_default();
        values.insert(
            "goal",
            format!("{goal}\n\n{}", attachments(&order.options().attachments)),
        );
    }
    if let Some(part) = order.options().part() {
        let goal = values.remove("goal").unwrap_or_default();
        values.insert("goal", super::parts::part_goal(&goal, part));
    }
    if kind == PromptKind::Plan && order.spec_role() == Role::Planner {
        values.insert("answers", crate::split::answers_text(order.family().clarifications()));
        values.insert("choices", crate::split::planner_choices(super::plan::may_ask(order)));
    }
    if let Some(findings) = order.review().findings() {
        values.insert("findings", findings.to_string());
    }
    if let Some(comment) = order.review().comment() {
        values.insert("comment", format!("The user's comment:\n{comment}"));
    }
    if !order.options().scope.is_empty() {
        let list: Vec<String> = order.options().scope.iter().map(|p| format!("- {p}")).collect();
        values.insert("scope", format!("## Path scope\n\n{}", list.join("\n")));
    }
    if kind == PromptKind::Handoff {
        values.insert("summary", summary(order));
    }
    if builds(kind) && order.contract_due() {
        values.insert("contract", crate::contract::instructions());
    }
    if kind == PromptKind::Review {
        values.insert("schema", VERDICT_SCHEMA.to_string());
        let gates: Vec<String> = order
            .review()
            .gates()
            .iter()
            .map(|g| {
                let log = g
                    .command
                    .as_ref()
                    .map(|c| untrusted("a gate log", &c.excerpt))
                    .unwrap_or_default();
                format!(
                    "- {}: {}\n{log}",
                    g.name,
                    if g.failure.is_none() { "passed" } else { "failed" }
                )
            })
            .collect();
        values.insert("gates", format!("## Gate results\n\n{}", gates.join("\n")));
        if let Some((diff, commits)) = scratch.and_then(|s| s.review_input.clone()) {
            values.insert("diff", untrusted("the diff of the change", &diff));
            values.insert("commits", untrusted("the commit messages", &commits));
        }
    }
    let template = rules.template(kind);
    let mut text = render(template, &values);
    for key in ["answers", "choices", "spec", "contract"] {
        if let Some(value) = values
            .get(key)
            .filter(|v| !v.is_empty() && !has_placeholder(template, key))
        {
            text = format!("{text}\n{value}\n");
        }
    }
    text
}
