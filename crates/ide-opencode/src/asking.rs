//! The permission rules of a session that asks for more than its agent, made from the agent's own.

use ide_agent_core::json::{lenient, read};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::launch::{Asks, Tools};

/// The actions that only read.
const READING: [&str; 6] = ["read", "glob", "grep", "skill", "question", "websearch"];

/// The action of every tool that changes files.
const EDIT: &str = "edit";

/// One rule of OpenCode's permission list, in which the last match wins.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Rule {
    #[serde(default, deserialize_with = "lenient")]
    action: String,
    #[serde(default, deserialize_with = "lenient")]
    resource: String,
    #[serde(default, deserialize_with = "lenient")]
    effect: String,
}

impl Rule {
    fn new(action: &str, resource: &str, effect: &str) -> Rule {
        Rule {
            action: action.into(),
            resource: resource.into(),
            effect: effect.into(),
        }
    }
}

/// The rules of the agent `id` in a `GET /api/agent` answer.
pub(crate) fn of_agent(agents: &Value, id: &str) -> Vec<Rule> {
    let listed = agents["data"].as_array().into_iter().flatten();
    listed
        .filter(|agent| agent["id"] == id)
        .flat_map(|agent| agent["permissions"].as_array().into_iter().flatten())
        .map(read)
        .collect()
}

/// `rules` with every permission `asks` covers turned into a question. What they forbid stays forbidden, and the app's
/// `tools` run, since the app asks for them itself.
pub(crate) fn rules(rules: &[Rule], asks: Asks, tools: Option<&Tools>) -> Vec<Rule> {
    let mut all = everything("*", asks, tools);
    for rule in rules {
        match (rule.effect.as_str(), rule.action.as_str()) {
            ("allow", "*") => all.extend(everything(&rule.resource, asks, tools)),
            ("allow", action) if !runs(asks, action) => all.push(Rule::new(action, &rule.resource, "ask")),
            _ => all.push(rule.clone()),
        }
    }
    all
}

/// Whether `action` runs without a question.
fn runs(asks: Asks, action: &str) -> bool {
    READING.contains(&action) || (asks == Asks::AllButEdits && action == EDIT)
}

/// What stands for a permission to do everything with `resource`.
fn everything(resource: &str, asks: Asks, tools: Option<&Tools>) -> Vec<Rule> {
    let mut all = vec![Rule::new("*", resource, "ask")];
    let running = READING.into_iter().chain([EDIT]).filter(|action| runs(asks, action));
    all.extend(running.map(|action| Rule::new(action, resource, "allow")));
    if let Some(tools) = tools {
        all.push(Rule::new(&format!("{}_*", tools.name), resource, "allow"));
        let asked = tools.asked.iter().filter(|_| !runs(asks, EDIT));
        all.extend(asked.map(|tool| Rule::new(&format!("{}_{tool}", tools.name), resource, "ask")));
    }
    all
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The effect of the last rule that names `action` and matches `resource`.
    fn effect(rules: &[Rule], action: &str, resource: &str) -> String {
        let matches = |pattern: &str, text: &str| match pattern.strip_suffix('*') {
            Some(start) => text.starts_with(start),
            None => pattern == text,
        };
        (rules.iter().rev())
            .find(|rule| matches(&rule.action, action) && matches(&rule.resource, resource))
            .map(|rule| rule.effect.clone())
            .unwrap_or_default()
    }

    #[test]
    fn a_session_reads_and_asks_for_the_rest() {
        let agents = json!({"data": [{"id": "plan", "permissions": []}, {"id": "build", "permissions": [
            {"action": "*", "resource": "*", "effect": "allow"},
            {"action": "read", "resource": ".env", "effect": "ask"},
            {"action": "shell", "resource": "git status", "effect": "allow"},
            {"action": "shell", "resource": "git push*", "effect": "deny"},
        ]}]});
        let tools = Tools {
            name: "app".into(),
            command: Vec::new(),
            asked: vec!["rename_symbol".into()],
        };
        let own = of_agent(&agents, "build");
        let rules = rules(&own, Asks::Everything, Some(&tools));
        for (action, resource, wanted) in [
            ("read", "src/main.rs", "allow"),
            ("read", ".env", "ask"),
            ("edit", "src/main.rs", "ask"),
            ("shell", "git status", "ask"),
            ("shell", "git push origin", "deny"),
            ("webfetch", "https://example.com", "ask"),
            ("opencode_api", "POST /api/session", "ask"),
            ("subagent", "general", "ask"),
            ("other_tool", "*", "ask"),
            ("app_workspaces", "*", "allow"),
            ("app_rename_symbol", "*", "ask"),
        ] {
            assert_eq!(effect(&rules, action, resource), wanted, "{action} {resource}");
        }
        let rules = super::rules(&own, Asks::AllButEdits, Some(&tools));
        for (action, resource, wanted) in [
            ("edit", "src/main.rs", "allow"),
            ("app_rename_symbol", "*", "allow"),
            ("shell", "cargo test", "ask"),
            ("external_directory", "/etc/*", "ask"),
        ] {
            assert_eq!(effect(&rules, action, resource), wanted, "{action} {resource}");
        }
    }

    #[test]
    fn an_agent_whose_rules_are_unknown_asks_too() {
        assert_eq!(effect(&rules(&[], Asks::Everything, None), "edit", "a"), "ask");
    }
}
