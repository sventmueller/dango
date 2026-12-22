//! What the user picked last for an agent, which the app keeps and a new session starts with.

use serde::{Deserialize, Serialize};

/// The model, reasoning effort and permission mode the user picked for an agent, each as the agent names it; unset
/// leaves the agent's own default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AgentChoice {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// How much the model thinks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// What runs without asking.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// Whether sessions connect to Remote Control; `None` follows the agent's own setting.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<bool>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_keeps_only_what_the_user_picked() {
        let picked = AgentChoice {
            model: Some("opus".into()),
            effort: None,
            mode: Some("plan".into()),
            remote: Some(false),
        };
        let text = serde_json::to_string(&picked).unwrap();
        assert_eq!(text, r#"{"model":"opus","mode":"plan","remote":false}"#);
        assert_eq!(serde_json::from_str::<AgentChoice>(&text).unwrap(), picked);
        assert_eq!(
            serde_json::from_str::<AgentChoice>("{}").unwrap(),
            AgentChoice::default()
        );
    }
}
