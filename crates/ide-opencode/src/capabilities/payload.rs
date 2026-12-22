//! The parts of `Model.Info`, `Agent.Info`, `Provider.Info`, `Command.Info`, `Session.Info` and `Model.Ref` the
//! capabilities read, named as the schema names them; every field is lenient (`ide_agent_core::json`).

use ide_agent_core::json::{Each, List, lenient, object};
use serde::Deserialize;

use super::ModelRef;

/// A `Model.Ref`.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ModelRefInfo {
    #[serde(default, rename = "providerID", deserialize_with = "lenient")]
    pub(crate) provider_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) variant: Option<String>,
}

impl ModelRefInfo {
    /// The reference; `None` without a provider or a model.
    pub(crate) fn model_ref(self) -> Option<ModelRef> {
        Some(ModelRef {
            provider: self.provider_id?,
            model: self.id?,
            variant: self.variant,
        })
    }
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ModelInfo {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
    #[serde(default, rename = "modelID", deserialize_with = "lenient")]
    pub(crate) model_id: Option<String>,
    #[serde(default, rename = "providerID", deserialize_with = "lenient")]
    pub(crate) provider_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) name: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) variants: List<Variant>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) capabilities: ModelCapabilities,
    #[serde(default, deserialize_with = "object")]
    pub(crate) limit: Limit,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) status: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) enabled: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct Variant {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ModelCapabilities {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) input: Each<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct Limit {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) context: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct AgentInfo {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) name: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) description: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) mode: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) hidden: bool,
    #[serde(default, deserialize_with = "object")]
    pub(crate) model: ModelRefInfo,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ProviderInfo {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) name: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) activation: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct CommandInfo {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) name: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) description: Option<String>,
}

/// What a `Session.Info` says of the session's agent, model and folder.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct SessionSettings {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) agent: Option<String>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) model: ModelRefInfo,
    #[serde(default, deserialize_with = "object")]
    pub(crate) location: Location,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct Location {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) directory: Option<String>,
}

/// The model `GET /api/model/default` answers with, which names the provider's id of it `modelID` or `id`.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct DefaultModel {
    #[serde(default, rename = "providerID", deserialize_with = "lenient")]
    pub(crate) provider_id: Option<String>,
    #[serde(default, rename = "modelID", deserialize_with = "lenient")]
    pub(crate) model_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use crate::capabilities::{Agent, AgentMode, Capabilities, Command, Model, Provider};

    use super::*;

    #[test]
    fn a_model_reference_needs_its_provider_and_model() {
        let full = ModelRef::from_json(&json!({"providerID": "p", "id": "m", "variant": "high"})).unwrap();
        assert_eq!(full.variant.as_deref(), Some("high"));
        assert_eq!(
            ModelRef::from_json(&json!({"providerID": "p", "id": "m", "variant": 1}))
                .unwrap()
                .variant,
            None
        );
        assert_eq!(ModelRef::from_json(&json!({"providerID": "p"})), None);
        assert_eq!(ModelRef::from_json(&json!({"providerID": 1, "id": "m"})), None);
        assert_eq!(ModelRef::from_json(&json!(["p", "m"])), None);
        assert_eq!(ModelRef::from_json(&Value::Null), None);
    }

    #[test]
    fn a_model_reads_whole_and_partial() {
        let model = Model::from_json(
            &json!({"id": "e", "providerID": "p", "variants": [{"id": "high"}, "max", {"id": 1}],
            "capabilities": {"input": ["text", 2, "image"]}, "limit": {"context": 5}, "enabled": false}),
        )
        .unwrap();
        assert_eq!(
            (model.model_id.as_str(), model.name.as_str(), model.status.as_str()),
            ("e", "", "")
        );
        assert_eq!(model.variants, ["high"]);
        assert_eq!(model.input, ["text", "image"]);
        assert_eq!(model.context, Some(5));
        assert!(!model.enabled);
        let odd = Model::from_json(
            &json!({"id": "e", "modelID": 3, "providerID": "p", "variants": {"id": "x"},
            "capabilities": {"input": "text"}, "limit": {"context": 0}, "enabled": "no"}),
        )
        .unwrap();
        assert_eq!(
            odd.model_id, "e",
            "a model id of another type falls back to the entry's"
        );
        assert!(odd.variants.is_empty() && odd.input.is_empty());
        assert_eq!(odd.context, None);
        assert!(odd.enabled, "a model is enabled unless it says otherwise");
        let shapeless =
            Model::from_json(&json!({"id": "e", "providerID": "p", "capabilities": [], "limit": 7})).unwrap();
        assert_eq!((shapeless.input.len(), shapeless.context), (0, None));
        assert_eq!(Model::from_json(&json!({"id": "e"})), None);
        assert_eq!(Model::from_json(&json!("e")), None);
    }

    #[test]
    fn an_agent_provider_and_command_read_whole_and_partial() {
        let agent = Agent::from_json(&json!({"id": "a", "mode": "all", "hidden": true, "description": "",
            "model": {"providerID": "p", "id": "m"}}))
        .unwrap();
        assert_eq!(
            (agent.mode, agent.hidden, agent.description),
            (AgentMode::All, true, None)
        );
        assert_eq!(agent.model.unwrap().id(), "p/m");
        let odd = Agent::from_json(&json!({"id": "a", "mode": 1, "hidden": "yes", "model": "p/m"})).unwrap();
        assert_eq!((odd.mode, odd.hidden, odd.model), (AgentMode::Primary, false, None));
        assert_eq!(Agent::from_json(&json!({"name": "a"})), None);
        let provider = Provider::from_json(&json!({"id": "p", "name": 1})).unwrap();
        assert_eq!((provider.name.as_str(), provider.activation.as_str()), ("", ""));
        assert_eq!(Provider::from_json(&json!([])), None);
        assert_eq!(
            Command::from_json(&json!({"name": "x", "description": 2}))
                .unwrap()
                .description,
            None
        );
        assert_eq!(Command::from_json(&json!({"name": 2})), None);
    }

    #[test]
    fn a_session_and_the_default_model_teach_only_what_they_hold() {
        let mut caps = Capabilities::default();
        caps.learn_session(&json!({"agent": "plan", "model": {"providerID": "p", "id": "m"},
            "location": {"directory": "/w"}}));
        caps.learn_session(&json!({"agent": 1, "model": {"providerID": "p"}, "location": "/x"}));
        assert_eq!(caps.agent.as_deref(), Some("plan"));
        assert_eq!(caps.model.as_ref().unwrap().id(), "p/m");
        assert_eq!(caps.cwd.as_deref(), Some(std::path::Path::new("/w")));
        caps.learn_default(&json!({"data": {"providerID": "p", "id": "m", "variant": "high"}}));
        assert_eq!(
            caps.default_model.as_ref().map(|m| (m.id(), m.variant.clone())),
            Some(("p/m".into(), None))
        );
        caps.learn_default(&json!({"data": {"providerID": "p", "modelID": "n", "id": "m"}}));
        assert_eq!(caps.default_model.as_ref().unwrap().model, "n");
        caps.learn_default(&json!({"data": ["p", "m"]}));
        assert_eq!(caps.default_model, None);
        caps.learn_default(&json!({"data": {"providerID": "p"}}));
        assert_eq!(caps.default_model, None);
    }

    #[test]
    fn a_list_reads_only_an_array_and_skips_what_is_no_item() {
        let mut caps = Capabilities::default();
        caps.learn_providers(&json!({"data": [{"id": "a"}, "b", {"name": "c"}, {"id": "d"}]}));
        let ids: Vec<&str> = caps.providers.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["a", "d"]);
        caps.learn_providers(&json!({"data": {"id": "a"}}));
        assert!(caps.providers.is_empty());
        caps.learn_commands(&json!([{"name": "x"}]));
        assert!(caps.commands.is_empty());
    }
}
