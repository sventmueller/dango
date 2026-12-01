//! What the further management calls take and answer: hooks, permission profiles, reviews, goals, apps,
//! experimental features, memories, collaboration modes and token usage.

use std::path::PathBuf;

use serde::Deserialize;
use serde_json::{Value, json};

/// The hooks of one folder.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Hooks {
    /// The folder.
    pub cwd: PathBuf,
    /// Its hooks.
    pub hooks: Vec<Hook>,
    /// What Codex warns about.
    #[serde(default)]
    pub warnings: Vec<String>,
    /// The hook files that could not be read.
    #[serde(default)]
    pub errors: Vec<HookError>,
}

/// A hook file that could not be read.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct HookError {
    /// The file.
    pub path: String,
    /// What went wrong.
    pub message: String,
}

/// A hook.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hook {
    /// Its key.
    pub key: String,
    /// The event it runs on, such as `preToolUse`.
    #[serde(rename = "eventName")]
    pub event: String,
    /// Which tools or prompts it applies to.
    #[serde(default)]
    pub matcher: Option<String>,
    /// What it runs.
    #[serde(flatten)]
    pub handler: HookHandler,
    /// The file that defines it.
    pub source_path: PathBuf,
    /// Where that file belongs, such as `user`, `project` or `plugin`.
    pub source: String,
    /// `managed`, `untrusted`, `trusted` or `modified`.
    pub trust_status: String,
    /// Whether Codex runs it.
    pub enabled: bool,
    /// Whether an administrator set it.
    #[serde(default)]
    pub is_managed: bool,
    /// The plugin that brings it.
    #[serde(default)]
    pub plugin_id: Option<String>,
    /// How long it may run.
    #[serde(default)]
    pub timeout_sec: u64,
}

/// What a hook runs.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "handlerType", rename_all = "camelCase")]
pub enum HookHandler {
    /// A shell command.
    Command {
        /// The command line.
        command: String,
        /// Whether the turn goes on without waiting for it.
        #[serde(default, rename = "async")]
        background: bool,
    },
    /// A tool of an MCP server.
    McpTool {
        /// The server.
        server: String,
        /// The tool.
        tool: String,
    },
    /// A prompt to the model.
    Prompt,
    /// An agent.
    Agent,
    /// A kind this crate does not know yet.
    #[serde(other)]
    Other,
}

/// A permission profile Codex offers.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PermissionProfile {
    /// Its id, such as `:workspace`.
    pub id: String,
    /// What it allows.
    #[serde(default)]
    pub description: Option<String>,
    /// Whether the configuration lets it be chosen.
    pub allowed: bool,
}

/// What a review looks at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewTarget {
    /// The working tree: staged, unstaged and untracked files.
    Uncommitted,
    /// The changes against this base branch.
    BaseBranch(String),
    /// The changes of one commit.
    Commit {
        /// The commit.
        sha: String,
        /// Its subject, for the display.
        title: Option<String>,
    },
    /// Free instructions.
    Custom(String),
}

impl ReviewTarget {
    pub(crate) fn json(&self) -> Value {
        match self {
            ReviewTarget::Uncommitted => json!({"type": "uncommittedChanges"}),
            ReviewTarget::BaseBranch(branch) => json!({"type": "baseBranch", "branch": branch}),
            ReviewTarget::Commit { sha, title } => json!({"type": "commit", "sha": sha, "title": title}),
            ReviewTarget::Custom(instructions) => json!({"type": "custom", "instructions": instructions}),
        }
    }
}

/// A review that has started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewStarted {
    /// The thread it runs in, this one for an inline review.
    pub thread_id: String,
    /// Its turn.
    pub turn_id: Option<String>,
}

pub(crate) fn review_started(result: Value) -> Result<ReviewStarted, crate::SessionError> {
    let thread_id = crate::protocol::text(&result, "reviewThreadId")
        .ok_or_else(|| crate::SessionError::Malformed("review/start has no reviewThreadId".into()))?;
    Ok(ReviewStarted {
        thread_id: thread_id.to_string(),
        turn_id: result
            .get("turn")
            .and_then(|t| crate::protocol::text(t, "id"))
            .map(str::to_string),
    })
}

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

/// An app (connector) Codex can use.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct App {
    /// Its id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// What it does.
    #[serde(default)]
    pub description: Option<String>,
    /// Whether the account has connected it.
    #[serde(default)]
    pub is_accessible: bool,
    /// Whether Codex uses it.
    #[serde(default = "yes")]
    pub is_enabled: bool,
    /// The page that connects it.
    #[serde(default)]
    pub install_url: Option<String>,
    /// The plugins that bring it.
    #[serde(default)]
    pub plugin_display_names: Vec<String>,
}

fn yes() -> bool {
    true
}

/// An experimental feature of Codex.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExperimentalFeature {
    /// Its key, which switching it names.
    pub name: String,
    /// `beta`, `underDevelopment`, `stable`, `deprecated` or `removed`.
    pub stage: String,
    /// The name it shows.
    #[serde(default)]
    pub display_name: Option<String>,
    /// What it does.
    #[serde(default)]
    pub description: Option<String>,
    /// What Codex announces about it.
    #[serde(default)]
    pub announcement: Option<String>,
    /// Whether it is on.
    pub enabled: bool,
    /// Whether it is on unless configured otherwise.
    pub default_enabled: bool,
}

/// Where the memories stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct MemoryStatus {
    /// How many threads went into them.
    #[serde(rename = "v2ConsolidatedThreads")]
    pub consolidated_threads: u64,
    /// Whether they are ready for use.
    #[serde(rename = "v2Ready")]
    pub ready: bool,
}

/// A collaboration mode, such as plan.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CollaborationMode {
    /// The name it shows.
    pub name: String,
    /// The mode `turn/start` names, such as `plan`.
    #[serde(default)]
    pub mode: Option<String>,
    /// The model it suggests.
    #[serde(default)]
    pub model: Option<String>,
    /// The reasoning effort it suggests.
    #[serde(default)]
    pub reasoning_effort: Option<String>,
}

/// The account's token usage.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    /// The totals.
    pub summary: UsageSummary,
    /// The tokens per day.
    #[serde(default, rename = "dailyUsageBuckets", deserialize_with = "or_empty")]
    pub daily: Vec<DailyUsage>,
}

fn or_empty<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<DailyUsage>, D::Error> {
    Ok(Option::<Vec<DailyUsage>>::deserialize(deserializer)?.unwrap_or_default())
}

/// The totals of the account's token usage; what Codex does not know is `None`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    /// All tokens.
    #[serde(default)]
    pub lifetime_tokens: Option<u64>,
    /// The most tokens of one day.
    #[serde(default)]
    pub peak_daily_tokens: Option<u64>,
    /// The longest turn, in seconds.
    #[serde(default)]
    pub longest_running_turn_sec: Option<u64>,
    /// The days in a row up to today.
    #[serde(default)]
    pub current_streak_days: Option<u64>,
    /// The most days in a row.
    #[serde(default)]
    pub longest_streak_days: Option<u64>,
}

/// The tokens of one day.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyUsage {
    /// The day, as `YYYY-MM-DD`.
    pub start_date: String,
    /// Its tokens.
    pub tokens: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hooks_goals_and_usage_read_into_their_types() {
        let hook: Hook = crate::session::typed(json!({"key": "k", "eventName": "preToolUse", "matcher": "Bash",
            "handlerType": "command", "command": "./check.sh", "sourcePath": "/w/.codex/hooks.json",
            "source": "project", "trustStatus": "untrusted", "enabled": true, "isManaged": false,
            "currentHash": "h", "displayOrder": 0, "timeoutSec": 30}))
        .unwrap();
        assert_eq!(
            hook.handler,
            HookHandler::Command {
                command: "./check.sh".into(),
                background: false
            }
        );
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
        let usage: Usage =
            crate::session::typed(json!({"summary": {"lifetimeTokens": 9}, "dailyUsageBuckets": null})).unwrap();
        assert_eq!(usage.summary.lifetime_tokens, Some(9));
        assert!(usage.daily.is_empty());
    }

    fn goal_params_of_a_pause() -> Value {
        GoalUpdate {
            status: Some(GoalStatus::Paused),
            ..GoalUpdate::default()
        }
        .params("t")
    }
}
