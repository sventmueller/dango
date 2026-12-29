//! What the factory may draw on (E170, C64, C65): the paths the app reported, their quotas, the day's spending and
//! the figures routing's tie-break reads, with the routing and budget checks that read them.

use std::collections::BTreeMap;

use super::Cx;
use super::ledger::Ledger;
use super::parts::Families;
use super::session::{role_list, station_role};
use crate::budget::{BudgetScope, DailyAccount, Spend, UsageReport};
use crate::checks::Cause;
use crate::effect::AppEffect;
use crate::event::Event;
use crate::evidence::Deviation;
use crate::ids::OrderId;
use crate::metrics::Metrics;
use crate::order::Order;
use crate::quota::QuotaBook;
use crate::routing::{Agent, AgentStatus, RankEntry, Route, RouteContext, route};
use crate::services::OrderServices;
use crate::station::Role;
use crate::workflow::rules::Rules;

/// The paths, quotas, daily account and figures a factory routes and budgets with.
#[derive(Debug, Clone, Default)]
pub struct Supply {
    pub(super) agents: BTreeMap<Agent, AgentStatus>,
    pub(super) quotas: QuotaBook,
    pub(super) day: DailyAccount,
    /// Why nobody knows what the day spent; `day` then lacks it.
    pub(super) day_unread: Option<Cause>,
    pub(super) metrics: Metrics,
}

impl Supply {
    /// The quotas observed, for the app to keep in its state.
    pub fn quotas(&self) -> &QuotaBook {
        &self.quotas
    }

    pub fn day(&self) -> &DailyAccount {
        &self.day
    }

    /// Whether nobody knows what the day spent, so [`Supply::day`] is no answer to it.
    pub fn day_unread(&self) -> bool {
        self.day_unread.is_some()
    }

    /// The figures routing's tie-break reads, as the app last handed them in.
    pub fn metrics(&self) -> &Metrics {
        &self.metrics
    }

    /// What the app said about each path.
    pub fn agents(&self) -> &BTreeMap<Agent, AgentStatus> {
        &self.agents
    }

    /// The first budget scope reached for `order`, counting the billing service `service`.
    pub(super) fn budget_reached(
        &self,
        families: &Families,
        order: &Order,
        service: Option<&str>,
    ) -> Option<BudgetScope> {
        let budgets = families.rules().budgets();
        let (order_budget, spent) = families.budget_of(order);
        if order_budget.reached(&spent).is_some() {
            return Some(BudgetScope::Order);
        }
        if budgets.day().reached(self.day.total()).is_some() {
            return Some(BudgetScope::Day);
        }
        let service = service?;
        let spent = self.day.provider(service).copied().unwrap_or_default();
        budgets
            .provider(service)
            .and_then(|b| b.reached(&spent))
            .map(|_| BudgetScope::Provider(service.to_string()))
    }

    pub(super) fn route_for(
        &self,
        families: &Families,
        now_wall: u64,
        order: &Order,
        role: Role,
        list: &[RankEntry],
        excluded: &[usize],
    ) -> Route {
        let rules = families.rules();
        let fresh = order.crew().visit_turns() == 0;
        let start_limit = if fresh {
            rules.limits().window_start_share()
        } else {
            1.0
        };
        let reached = |service: Option<&str>| self.budget_reached(families, order, service);
        let risk = order.risk();
        let first_pass = |entry: &RankEntry| self.metrics.rate(role, &entry.agent, entry.model.as_deref(), risk);
        let limited = order.options().limited_entry(role);
        let limited = limited.map(|entry| BTreeMap::from([(entry.agent.clone(), OrderServices::status(&entry))]));
        let cx = RouteContext {
            agents: limited.as_ref().unwrap_or(&self.agents),
            quotas: &self.quotas,
            now_wall,
            start_limit,
            budget_reached: &reached,
            excluded,
            builders: order.crew().builders(),
            rule: rules.reviewer_rule(),
            first_pass: &first_pass,
        };
        route(role, list, &cx)
    }

    /// Whether routing would find an entry for the role of `order`'s station now, without recording anything.
    pub(super) fn can_route(&self, families: &Families, now_wall: u64, order: &Order) -> bool {
        let role = station_role(order);
        let list = role_list(families.rules(), order, role);
        self.route_for(families, now_wall, order, role, &list, order.crew().excluded())
            .choice
            .is_some()
    }

    /// Counts what `role`'s thread used since the report its spending was last counted up to, which the log keeps,
    /// so a resumed thread that reports its whole usage again is not counted twice.
    pub(super) fn spent(
        &mut self,
        ledger: &mut Ledger,
        rules: &Rules,
        cx: &mut Cx,
        id: &OrderId,
        role: Role,
        report: UsageReport,
    ) {
        let Some(order) = ledger.orders.get(id) else { return };
        let status = order
            .crew()
            .session(role)
            .and_then(|s| self.agents.get(&s.entry().agent))
            .cloned();
        let service = status.as_ref().and_then(|s| s.service.clone());
        let has_quota = status
            .as_ref()
            .is_some_and(|s| s.account.is_some() && s.service.is_some());
        let previous = order
            .accounts()
            .usage_counted(role)
            .copied()
            .filter(|before| !counts_anew(before, &report));
        let before = previous.unwrap_or_default();
        let dollars = match (report.dollars, before.dollars) {
            (Some(now), Some(then)) => (now - then).max(0.0),
            (Some(now), None) => now,
            _ => 0.0,
        };
        let tokens = match (report.tokens_reliable, report.tokens, before.tokens) {
            (true, Some(now), Some(then)) => now.saturating_sub(then),
            (true, Some(now), None) => now,
            _ => 0,
        };
        let unmetered = report.dollars.is_none() && !(report.tokens_reliable && report.tokens.is_some()) && !has_quota;
        let spend = Spend::new(dollars, tokens, 0.0);
        let first = previous.is_none();
        if spend.is_zero() && !(unmetered && first) {
            return;
        }
        let counted = Counted {
            service,
            spend,
            unmetered,
            total: Some(report),
        };
        self.record_spend(ledger, rules, cx, id, role, counted);
    }

    pub(super) fn record_spend(
        &mut self,
        ledger: &mut Ledger,
        rules: &Rules,
        cx: &mut Cx,
        id: &OrderId,
        role: Role,
        counted: Counted,
    ) {
        let Counted {
            service,
            spend,
            unmetered,
            total,
        } = counted;
        ledger.emit(
            cx,
            id,
            Event::Spent {
                role,
                service: service.clone(),
                spend,
                unmetered,
                total,
            },
        );
        if !spend.is_zero() {
            let day = self.day.day().to_string();
            self.day.add(&day, service.as_deref(), &spend);
            cx.effect(AppEffect::AddToDay {
                order: id.clone(),
                service: service.clone(),
                spend,
            });
        }
        let Some(order) = ledger.orders.get(id) else { return };
        let over = self
            .budget_reached(&Families::over(&ledger.orders, rules), order, service.as_deref())
            .is_some();
        if over && order.crew().turn().is_some() && !order.accounts().metering().overshoot {
            ledger.emit(
                cx,
                id,
                Event::Deviated {
                    deviation: Deviation::BudgetOvershoot,
                },
            );
        }
    }
}

/// Spending of a role to record: what it cost on which service, and the usage report it was counted up to.
pub(super) struct Counted {
    pub(super) service: Option<String>,
    pub(super) spend: Spend,
    pub(super) unmetered: bool,
    pub(super) total: Option<UsageReport>,
}

/// Whether a thread's usage `now` counts from zero again rather than on from `before`: a figure went down, as when
/// a path reports only what its new process used.
fn counts_anew(before: &UsageReport, now: &UsageReport) -> bool {
    let less = |now: Option<f64>, then: Option<f64>| matches!((now, then), (Some(now), Some(then)) if now < then);
    let fewer = matches!((now.tokens, before.tokens), (Some(now), Some(then)) if now < then);
    less(now.dollars, before.dollars) || fewer
}
