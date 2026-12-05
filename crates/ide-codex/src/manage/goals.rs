//! A thread's goal, which Codex pursues over several turns: what the goal calls take and answer.

use serde::Deserialize;
use serde_json::{Value, json};

/// Where a goal stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GoalStatus {
    /// Codex works towards it.
    Active,
    /// The user paused it.
    Paused,
    /// Codex cannot go on without the user.
    Blocked,
    /// The plan's usage limit stopped it.
    UsageLimited,
    /// Its token budget is spent.
    BudgetLimited,
    /// It is reached.
    Complete,
    /// A state this crate does not know yet.
    #[serde(other)]
    Other,
}

impl GoalStatus {
    /// The name on the wire; `None` for one this crate does not know.
    pub fn wire(self) -> Option<&'static str> {
        Some(match self {
            GoalStatus::Active => "active",
            GoalStatus::Paused => "paused",
            GoalStatus::Blocked => "blocked",
            GoalStatus::UsageLimited => "usageLimited",
            GoalStatus::BudgetLimited => "budgetLimited",
            GoalStatus::Complete => "complete",
            GoalStatus::Other => return None,
        })
    }
}

/// A thread's goal, which Codex pursues over several turns.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Goal {
    /// The thread.
    pub thread_id: String,
    /// What is to be reached.
    pub objective: String,
    /// Where it stands.
    pub status: GoalStatus,
    /// The most tokens it may take.
    #[serde(default)]
    pub token_budget: Option<u64>,
    /// The tokens it took so far.
    pub tokens_used: u64,
    /// The time it took so far, in seconds.
    pub time_used_seconds: u64,
    /// When it was set, in seconds since 1970.
    pub created_at: i64,
    /// When it changed last, in seconds since 1970.
    pub updated_at: i64,
}

/// A change of the goal; what is `None` stays as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GoalUpdate {
    /// The new objective.
    pub objective: Option<String>,
    /// The new state, such as `Paused`.
    pub status: Option<GoalStatus>,
    /// The new token budget.
    pub token_budget: Option<u64>,
}

impl GoalUpdate {
    pub(crate) fn params(&self, thread: &str) -> Value {
        let mut params = json!({"threadId": thread, "origin": "user"});
        if let Some(objective) = &self.objective {
            params["objective"] = json!(objective);
        }
        if let Some(status) = self.status.and_then(GoalStatus::wire) {
            params["status"] = json!(status);
        }
        if let Some(budget) = self.token_budget {
            params["tokenBudget"] = json!(budget);
        }
        params
    }
}

pub(crate) fn goal(result: Value) -> Result<Option<Goal>, crate::SessionError> {
    match result.get("goal") {
        None | Some(Value::Null) => Ok(None),
        Some(goal) => crate::session::typed(goal.clone()).map(Some),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_goal_reads_into_its_type_and_a_pause_into_its_params() {
        let goal = goal(
            json!({"goal": {"threadId": "t", "objective": "Ship", "status": "paused",
            "tokenBudget": null, "tokensUsed": 5, "timeUsedSeconds": 2, "createdAt": 1, "updatedAt": 2}}),
        )
        .unwrap()
        .unwrap();
        assert_eq!(goal.status, GoalStatus::Paused);
        assert_eq!(
            goal_params_of_a_pause(),
            json!({"threadId": "t", "origin": "user", "status": "paused"})
        );
    }

    fn goal_params_of_a_pause() -> Value {
        GoalUpdate {
            status: Some(GoalStatus::Paused),
            ..GoalUpdate::default()
        }
        .params("t")
    }
}
