//! The day's spending as it steers the orders (E168): a new day lifts the old one's budgets, and while nobody knows what
//! the day spent no turn starts (E508).

use super::parts::Families;
use super::{Cx, Factory};
use crate::budget::{BudgetScope, DailyAccount};
use crate::checks::{self, Cause};
use crate::effect::Effect;
use crate::fault::Fault;
use crate::ids::OrderId;
use crate::order::Order;
use crate::station::{Condition, FailReason, PauseReason};

impl Factory {
    /// Takes the daily account the app keeps, or why it cannot tell what the day spent. A new day lets orders go on that
    /// paused for the old day's budgets, and an account that is known again those that stopped without one.
    pub(super) fn set_day(&mut self, cx: &mut Cx, day: Result<DailyAccount, Cause>) {
        let day = match day {
            Ok(day) => day,
            Err(why) => return day_lost(self, cx, why),
        };
        let new = day.day() != self.supply.day.day();
        self.supply.day = day;
        let known_again = self.supply.day_unread.take().is_some();
        self.roll_day(cx);
        if new || known_again {
            self.retry_day_budgets(cx);
        }
        if known_again {
            for id in stopped_without_day(self, |_| true) {
                self.resume(cx, &id);
            }
        }
    }

    /// Starts the day afresh once the account's day is over on the wall clock, even while nothing spends, and lets
    /// orders paused for the old day's budgets go on (E168).
    pub(super) fn roll_day(&mut self, cx: &mut Cx) {
        if self.supply.day.current(cx.now.wall) {
            return;
        }
        self.supply.day = DailyAccount::default();
        self.retry_day_budgets(cx);
    }

    /// Resumes orders paused for the day's budget or a service's, once it is no longer reached.
    fn retry_day_budgets(&mut self, cx: &mut Cx) {
        let ids: Vec<OrderId> = self
            .ledger
            .orders
            .values()
            .filter(|o| match o.condition() {
                Condition::Paused(PauseReason::Budget {
                    scope: BudgetScope::Day,
                }) => self.supply.budget_reached(&Families::of(self), o, None).is_none(),
                Condition::Paused(PauseReason::Budget {
                    scope: BudgetScope::Provider(service),
                }) => self
                    .supply
                    .budget_reached(&Families::of(self), o, Some(service))
                    .is_none(),
                _ => false,
            })
            .map(|o| o.id().clone())
            .collect();
        for id in ids {
            self.resume(cx, &id);
        }
    }

    /// Whether an order waits for a new day: paused for the day's budget or a service's, which only the clock lifts.
    pub fn waits_for_day(&self) -> bool {
        self.ledger.orders.values().any(|o| {
            matches!(
                o.condition(),
                Condition::Paused(PauseReason::Budget {
                    scope: BudgetScope::Day | BudgetScope::Provider(_)
                })
            )
        })
    }
}

/// Nobody knows what the day spent, for the reason `why`, which the orders that stopped for it show from now on.
fn day_lost(factory: &mut Factory, cx: &mut Cx, why: Cause) {
    let fault = why.fault();
    for id in stopped_without_day(factory, |shown| *shown != fault) {
        factory
            .ledger
            .set_condition(cx, &id, Condition::Failed(unknown_day(fault.clone())));
    }
    factory.supply.day_unread = Some(why);
}

/// The orders that stopped because nobody knew what the day spent, with a reason that `fits`.
fn stopped_without_day(factory: &Factory, fits: impl Fn(&Fault) -> bool) -> Vec<OrderId> {
    let stopped = |order: &&Order| {
        matches!(order.condition(), Condition::Failed(FailReason::Effect { effect, fault })
            if effect == checks::DAY_BUDGET && fits(fault))
    };
    factory
        .ledger
        .orders
        .values()
        .filter(stopped)
        .map(|o| o.id().clone())
        .collect()
}

/// Whether nobody knows what the day spent; order `id`, which wanted a turn, then stops with why.
pub(super) fn day_unknown(factory: &mut Factory, cx: &mut Cx, id: &OrderId) -> bool {
    let Some(why) = factory.supply.day_unread.as_ref().map(Cause::fault) else {
        return false;
    };
    factory.ledger.not_run(cx, id, checks::DAY_BUDGET, why);
    true
}

/// The user lets order `id`, which stopped without the day's spending, go on: at once when it is known by now,
/// else once the app has read it again or set it aside.
pub(super) fn continue_without_day(factory: &mut Factory, cx: &mut Cx, id: &OrderId) {
    if factory.supply.day_unread() {
        cx.effect(Effect::ReadDay { order: id.clone() });
    } else {
        factory.resume(cx, id);
    }
}

fn unknown_day(fault: Fault) -> FailReason {
    FailReason::Effect {
        effect: checks::DAY_BUDGET.into(),
        fault,
    }
}
