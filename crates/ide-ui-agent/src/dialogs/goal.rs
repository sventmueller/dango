//! `/goal`: the goal the agent works towards over several turns, with how it stands and what it used so far; set a
//! new objective, pause or resume it, or drop it. An objective typed after the command is set at once, and the
//! overlay shows the goal anew whenever the agent tells it changed (`goal_changed`).

use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSView};
use splat_i18n::{t, tf};

use super::manage::Manage;
use super::model::{Goal, GoalStatus};
use super::{Open, answer, rows};
use crate::tab::AgentTab;
use crate::ui;
use ide_core::explain::Explained;

pub(super) fn fill(tab: &AgentTab, open: &Open, backend: &dyn Manage, rest: &str) {
    if !super::needs_session(tab, open, backend) {
        return;
    }
    open.frame.set_waiting();
    if !rest.is_empty() {
        let set = answer(tab.mtm, open, |tab, open, result: Result<(), Explained>| match result {
            Ok(()) => tab.overlays.refill(tab),
            Err(why) => rows::failed(tab, open, &why.0),
        });
        return backend.set_goal(Some(rest), None, Box::new(set));
    }
    backend.goal(Box::new(answer(
        tab.mtm,
        open,
        |tab, open, result: Result<Option<Goal>, Explained>| match result {
            Ok(goal) => show(tab, open, goal.as_ref()),
            Err(why) => rows::failed(tab, open, &why.0),
        },
    )));
}

fn show(tab: &AgentTab, open: &Open, goal: Option<&Goal>) {
    let mtm = tab.mtm;
    open.clear_fields();
    let mut views: Vec<Retained<NSView>> = Vec::new();
    match goal {
        None => views.push(rows::text(mtm, t("Kein Ziel gesetzt."))),
        Some(goal) => {
            for (name, value) in facts(goal) {
                views.push(rows::pair(mtm, Some(name), &value));
            }
        }
    }
    let field = rows::field(mtm, open, "objective", t("Was soll der Agent erreichen?"));
    let set = rows::button(mtm, open, t("Ziel setzen"), |tab| {
        let Some(open) = tab.overlays.current() else {
            return;
        };
        let objective = open.text("objective");
        if objective.is_empty() {
            return;
        }
        super::change(tab, move |backend, done| backend.set_goal(Some(&objective), None, done));
    });
    views.push(ui::row(mtm, 8.0, &[&field, &set]).into_super());
    open.frame.set_rows(&views);
    let buttons = buttons(tab, open, goal);
    let buttons: Vec<&NSButton> = buttons.iter().map(|button| &**button).collect();
    open.frame.set_buttons(&buttons);
}

/// Pause or resume as the goal stands, and Drop.
fn buttons(tab: &AgentTab, open: &Open, goal: Option<&Goal>) -> Vec<Retained<NSButton>> {
    let Some(goal) = goal else {
        return Vec::new();
    };
    let mtm = tab.mtm;
    let mut buttons = Vec::new();
    if let Some((title, next)) = next_status(goal.status) {
        let button = rows::button(mtm, open, title, move |tab| {
            super::change(tab, move |backend, done| backend.set_goal(None, Some(next), done));
        });
        buttons.push(button);
    }
    let clear = rows::button(mtm, open, t("Ziel löschen"), |tab| {
        crate::confirm::confirm(tab, t("Ziel löschen?"), t("Löschen"), |tab| {
            super::change(tab, |backend, done| backend.clear_goal(done));
        });
    });
    buttons.push(clear);
    buttons
}

/// The button that moves a goal on from `status` and the status it sets; none for a goal reached.
fn next_status(status: GoalStatus) -> Option<(&'static str, GoalStatus)> {
    match status {
        GoalStatus::Active => Some((t("Pausieren"), GoalStatus::Paused)),
        GoalStatus::Complete => None,
        GoalStatus::Paused | GoalStatus::Blocked | GoalStatus::UsageLimited | GoalStatus::BudgetLimited => {
            Some((t("Fortsetzen"), GoalStatus::Active))
        }
    }
}

fn status_name(status: GoalStatus) -> &'static str {
    match status {
        GoalStatus::Active => t("In Arbeit"),
        GoalStatus::Paused => t("Pausiert"),
        GoalStatus::Blocked => t("Wartet auf dich"),
        GoalStatus::UsageLimited => t("Nutzungsgrenze erreicht"),
        GoalStatus::BudgetLimited => t("Token-Budget aufgebraucht"),
        GoalStatus::Complete => t("Erreicht"),
    }
}

/// The rows that describe `goal`, by name.
fn facts(goal: &Goal) -> Vec<(&'static str, String)> {
    let budget = goal
        .token_budget
        .map_or_else(|| t("Ohne Grenze").to_string(), crate::format::tokens);
    vec![
        (t("Ziel"), goal.objective.clone()),
        (t("Stand"), status_name(goal.status).to_string()),
        (t("Token-Budget"), budget),
        (
            t("Verbrauch"),
            tf("{} Tokens", &[&crate::format::tokens(goal.tokens_used)]),
        ),
        (
            t("Laufzeit"),
            crate::format::elapsed(std::time::Duration::from_secs(goal.seconds_used)),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_goal_is_paused_while_it_runs_resumed_while_it_stops_and_left_once_reached() {
        assert_eq!(next_status(GoalStatus::Active).map(|n| n.1), Some(GoalStatus::Paused));
        for stopped in [
            GoalStatus::Paused,
            GoalStatus::Blocked,
            GoalStatus::UsageLimited,
            GoalStatus::BudgetLimited,
        ] {
            assert_eq!(next_status(stopped).map(|n| n.1), Some(GoalStatus::Active));
        }
        assert_eq!(next_status(GoalStatus::Complete), None);
    }

    #[test]
    fn the_facts_name_the_budget_or_that_there_is_none() {
        let goal = Goal {
            objective: "ship it".into(),
            status: GoalStatus::Active,
            token_budget: None,
            tokens_used: 1200,
            seconds_used: 65,
        };
        let facts = facts(&goal);
        assert_eq!(facts[0].1, "ship it");
        assert_eq!(facts[2].1, t("Ohne Grenze"));
        let limited = facts_of_budget(Some(50_000));
        assert_eq!(limited, crate::format::tokens(50_000));
    }

    fn facts_of_budget(budget: Option<u64>) -> String {
        let goal = Goal {
            objective: String::new(),
            status: GoalStatus::Paused,
            token_budget: budget,
            tokens_used: 0,
            seconds_used: 0,
        };
        facts(&goal)[2].1.clone()
    }
}
