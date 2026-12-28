//! What an automation has the factory do (E598, E601), what became of its orders, and the issues that wait for a
//! maintainer's release (E600), as the server's scheduler and the panel ask for them.

use ide_factory::options::{Flow, NewOrder, OptionProblem};
use ide_factory::release::{IssueRelease, NotReleased};
use ide_factory::workflow::recurring::Interval;
use ide_factory::{Condition, Order, OrderId, Station, WaitReason};
use serde::{Deserialize, Serialize};

use crate::words;

/// The work an automation asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "work", rename_all = "snake_case")]
pub enum AutomationWork {
    /// One order.
    Order {
        title: String,
        goal: String,
        flow: Flow,
        /// May be empty for [`Flow::Single`], and for [`Flow::Planned`] where a planner is ready.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        criteria: Vec<String>,
    },
    /// One order by a single agent for each released issue that has none yet, at most `most`, the oldest release first.
    Issues { most: u32 },
}

impl AutomationWork {
    /// The sheet of [`AutomationWork::Order`] for the automation `automation`; `None` for issues.
    pub fn order(&self, automation: &str) -> Option<NewOrder> {
        let AutomationWork::Order {
            title,
            goal,
            flow,
            criteria,
        } = self
        else {
            return None;
        };
        Some(NewOrder {
            title: title.clone(),
            goal: goal.clone(),
            criteria: criteria.join("\n"),
            flow: *flow,
            automation: Some(automation.to_string()),
            ..NewOrder::default()
        })
    }
}

/// An order made for an automation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadeOrder {
    pub id: OrderId,
    pub title: String,
}

/// What became of an [`AutomationWork`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "made", rename_all = "snake_case")]
pub enum Made {
    /// At least one order.
    Orders {
        orders: Vec<MadeOrder>,
    },
    Nothing {
        why: NoOrder,
    },
}

/// Why an automation got no order; [`words::no_order`] says it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum NoOrder {
    /// The folder is not trusted, or its factory still reads its logs.
    NoFactory,
    /// An earlier order of the automation is not finished.
    StillOpen { order: OrderId, title: String },
    /// No issue is released that has no order yet.
    NothingReleased,
    /// The order may not start as asked for.
    Refused { problems: Vec<OptionProblem> },
    /// The issues could not be read, or what was taken could not be kept, in the user's words.
    Failed { message: String },
}

/// Where an order stands, as its automation's run follows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderStanding {
    /// It works, is queued or paused.
    Working,
    /// It waits for the user before its acceptance.
    Question,
    Acceptance,
    /// Taken over, or kept as a branch.
    Done,
    Failed,
    Aborted,
}

impl OrderStanding {
    pub fn of(order: &Order) -> OrderStanding {
        match order.condition() {
            _ if order.station() == Station::Done => OrderStanding::Done,
            Condition::Running | Condition::Paused(_) => OrderStanding::Working,
            Condition::Waiting(WaitReason::Acceptance) => OrderStanding::Acceptance,
            Condition::Waiting(_) => OrderStanding::Question,
            Condition::Failed(_) => OrderStanding::Failed,
            Condition::Aborted => OrderStanding::Aborted,
        }
    }
}

/// An order with where it stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderState {
    pub id: OrderId,
    pub title: String,
    pub standing: OrderStanding,
    /// One line in the user's words, such as "wartet: Prüfbericht abnehmen".
    pub reason: String,
}

impl OrderState {
    pub fn of(order: &Order) -> OrderState {
        OrderState {
            id: order.id().clone(),
            title: order.title().to_string(),
            standing: OrderStanding::of(order),
            reason: words::order_condition(order),
        }
    }

    /// The state of an order that is made but has not reached its factory yet.
    pub fn arriving(id: &OrderId, title: &str) -> OrderState {
        OrderState {
            id: id.clone(),
            title: title.to_string(),
            standing: OrderStanding::Working,
            reason: words::condition(Station::Intake, &Condition::Running),
        }
    }
}

/// An open issue nobody released yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingIssue {
    pub number: u64,
    pub title: String,
    /// Its page, which names it for a release.
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// Its text as written; foreign text.
    pub body: String,
    /// What names this title and text for a release (`ide_factory::release::state_hash`).
    pub hash: String,
    /// Why its label is no release; [`words::not_released`] says it.
    pub why: NotReleased,
}

/// The issues of a folder that wait for a release.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingIssues {
    pub issues: Vec<WaitingIssue>,
    /// Why they could not be read, in the user's words; empty where they were.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub failure: String,
}

/// What became of a release the user gave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum ReleaseOutcome {
    Released { release: IssueRelease },
    Refused { why: ReleaseRefusal },
}

/// Why a release was not taken; [`words::release_refusal`] says it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum ReleaseRefusal {
    NoFactory,
    /// The signed-in account may not release issues of this project.
    BelowMaintainer {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<String>,
    },
    /// Title or text is no longer what the user saw.
    TextChanged,
    /// The issue is closed, or none of this project.
    NotOpen,
    /// The issue could not be read or the release not kept, in the user's words.
    Failed {
        message: String,
    },
}

/// A recurring order of the workflow file, which only the file changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecurringLine {
    pub title: String,
    /// [`words::interval`] says it.
    pub interval: Interval,
    /// Whether the user confirmed it on this machine, without which none comes.
    pub on: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    #[test]
    fn an_order_for_an_automation_names_it_and_takes_its_criteria_line_by_line() {
        let work = AutomationWork::Order {
            title: "Tidy".into(),
            goal: "Remove dead code.".into(),
            flow: Flow::Single,
            criteria: vec!["check passes".into(), "nothing public goes".into()],
        };
        let order = work.order("a-1").unwrap();
        assert_eq!(order.criteria, "check passes\nnothing public goes");
        assert_eq!(order.automation.as_deref(), Some("a-1"));
        assert!(AutomationWork::Issues { most: 3 }.order("a-1").is_none());
    }

    #[test]
    fn an_order_s_state_says_where_it_stands_in_one_line() {
        let id = OrderId("o1".into());
        for (factory, standing) in [
            (testing::waiting(), OrderStanding::Question),
            (testing::cleanup_failed("busy"), OrderStanding::Aborted),
        ] {
            let state = OrderState::of(factory.order(&id).unwrap());
            assert_eq!((state.standing, state.title.as_str()), (standing, "CSV export"));
            assert!(
                !state.reason.is_empty() && !state.reason.contains('\n'),
                "{}",
                state.reason
            );
        }
        assert_eq!(OrderState::arriving(&id, "x").standing, OrderStanding::Working);
    }

    #[test]
    fn every_reason_reads_as_a_sentence() {
        let reasons = [
            NoOrder::NoFactory,
            NoOrder::StillOpen {
                order: OrderId("o-1".into()),
                title: "Tidy".into(),
            },
            NoOrder::NothingReleased,
            NoOrder::Refused {
                problems: vec![OptionProblem::MissingGoal],
            },
            NoOrder::Failed { message: "Net.".into() },
        ];
        for reason in reasons {
            assert!(words::no_order(&reason).ends_with('.'), "{reason:?}");
        }
    }
}
