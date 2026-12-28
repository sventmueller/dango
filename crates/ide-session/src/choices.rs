//! What the user picked last for each agent and which models an agent offered, as the state file of `ide-core` keeps
//! them for the next sessions.

use std::collections::BTreeMap;

use ide_core::settings::StateKey;
use serde::{Deserialize, Serialize};

/// What the user picked last for each agent, by the agent's id, which its next sessions start with.
pub const AGENT_CHOICES: StateKey<BTreeMap<String, AgentChoice>> = StateKey::new("agentChoices", BTreeMap::new);

/// The models Claude Code offered in its last session, which the Software Factory's roles offer in turn.
pub const CLAUDE_MODELS: StateKey<Vec<KnownModel>> = StateKey::new("claudeModels", Vec::new);

/// A model an agent's CLI offered, with the efforts it takes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownModel {
    /// What the CLI takes.
    pub value: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub efforts: Vec<String>,
}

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

impl AgentChoice {
    /// This choice for Claude over ACP, with what the user picked for `claude` where it names nothing.
    pub fn or_of_claude(self, claude: AgentChoice) -> AgentChoice {
        let mode = self.mode.or(claude.mode);
        AgentChoice {
            model: self.model.or(claude.model),
            effort: self.effort.or(claude.effort),
            mode: claude_mode_over_acp(mode.as_deref()).into_iter().next(),
            remote: self.remote,
        }
    }
}

/// The modes Claude's adapter is put into for `mode` as a tab names it, the first it offers. One is always named, since
/// the adapter otherwise starts in the default mode of Claude's own settings, which may ask for nothing.
pub(crate) fn claude_mode_over_acp(mode: Option<&str>) -> Vec<String> {
    let wire = match mode {
        Some(crate::modes::PLAN_PLUS) => "plan",
        Some(mode) => mode,
        None => ASKING,
    };
    let mut modes = vec![wire.to_owned()];
    if wire != ASKING {
        modes.push(ASKING.to_owned());
    }
    modes
}

/// Claude's mode that asks before each change.
const ASKING: &str = "default";

#[cfg(test)]
mod tests {
    use ide_core::settings::State;

    use super::*;

    #[test]
    fn claude_over_acp_never_starts_in_a_mode_nobody_picked() {
        let picked = |mode: Option<&str>| AgentChoice {
            mode: mode.map(str::to_owned),
            ..AgentChoice::default()
        };
        let mode = |own, claude| picked(own).or_of_claude(picked(claude)).mode;
        assert_eq!(mode(None, None).as_deref(), Some("default"));
        assert_eq!(mode(None, Some("acceptEdits")).as_deref(), Some("acceptEdits"));
        assert_eq!(mode(Some("plan"), Some("auto")).as_deref(), Some("plan"));
        assert_eq!(mode(None, Some("planPlus")).as_deref(), Some("plan"));
        assert_eq!(claude_mode_over_acp(Some("auto")), ["auto", "default"]);
    }

    #[test]
    fn an_agents_choice_comes_back_and_a_missing_part_stays_unset() {
        let dir = ide_core::testing::scratch("agent-choices");
        let mut state = State::load(dir.join("state.json"));
        let mut choices = state.get(&AGENT_CHOICES);
        assert!(choices.is_empty());
        choices.insert(
            "claude".into(),
            AgentChoice {
                model: Some("opus".into()),
                effort: None,
                mode: Some("bypassPermissions".into()),
                remote: Some(false),
            },
        );
        state.set(&AGENT_CHOICES, &choices).unwrap();
        let text = std::fs::read_to_string(dir.join("state.json")).unwrap();
        assert!(!text.contains("effort"), "an unset part is left out: {text}");
        let again = State::load(dir.join("state.json")).get(&AGENT_CHOICES);
        assert_eq!(again, choices);
    }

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
