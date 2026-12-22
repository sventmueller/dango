//! What OpenCode and its session offer: the release, the agents (which the UI shows as modes), the models with their
//! variants (which it shows as efforts), the providers and the commands.

pub(crate) mod payload;

use std::path::PathBuf;

use ide_agent_core::json::read;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::json::Listed;
use crate::version::Version;
use payload::{AgentInfo, CommandInfo, DefaultModel, ModelInfo, ModelRefInfo, ProviderInfo, SessionSettings};

/// A model as a session names it: the provider, the model and the variant.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ModelRef {
    /// The provider, such as `anthropic`.
    pub provider: String,
    /// The provider's id of the model, which may contain `/`.
    pub model: String,
    /// The variant, such as `high`; OpenCode's choice when `None`.
    pub variant: Option<String>,
}

impl ModelRef {
    /// The model `provider/model`; the provider's id holds no `/`, so the first one splits.
    pub fn parse(id: &str) -> Option<ModelRef> {
        let (provider, model) = id.split_once('/')?;
        (!provider.is_empty() && !model.is_empty()).then(|| ModelRef {
            provider: provider.to_string(),
            model: model.to_string(),
            variant: None,
        })
    }

    /// `provider/model`, the value of the `model` option.
    pub fn id(&self) -> String {
        format!("{}/{}", self.provider, self.model)
    }

    /// The `Model.Ref` a response holds.
    pub fn from_json(value: &Value) -> Option<ModelRef> {
        read::<ModelRefInfo>(value).model_ref()
    }

    /// The `Model.Ref` a request takes.
    pub fn json(&self) -> Value {
        let mut value = json!({"providerID": self.provider, "id": self.model});
        if let Some(variant) = &self.variant {
            value["variant"] = json!(variant);
        }
        value
    }
}

/// A model as `GET /api/model` lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    /// OpenCode's id of the entry.
    pub id: String,
    /// The provider's id of the model, which a `ModelRef` names.
    pub model_id: String,
    pub provider: String,
    /// What the picker reads.
    pub name: String,
    /// The ids of its variants, such as reasoning levels.
    pub variants: Vec<String>,
    /// What it takes in, such as `text` and `image`.
    pub input: Vec<String>,
    /// The tokens its context holds.
    pub context: Option<u64>,
    /// `alpha`, `beta`, `deprecated` or `active`.
    pub status: String,
    pub enabled: bool,
}

impl Model {
    /// The model in a `Model.Info` of the API.
    pub fn from_json(value: &Value) -> Option<Model> {
        Model::from_info(read(value))
    }

    fn from_info(info: ModelInfo) -> Option<Model> {
        let id = info.id?;
        Some(Model {
            model_id: info.model_id.unwrap_or_else(|| id.clone()),
            id,
            provider: info.provider_id?,
            name: info.name.unwrap_or_default(),
            variants: info.variants.0.into_iter().filter_map(|v| v.id).collect(),
            input: info.capabilities.input.valid().cloned().collect(),
            context: info.limit.context.filter(|n| *n > 0),
            status: info.status.unwrap_or_default(),
            enabled: info.enabled.unwrap_or(true),
        })
    }

    /// `provider/model`, the value of the `model` option.
    pub fn reference(&self) -> String {
        format!("{}/{}", self.provider, self.model_id)
    }

    fn is(&self, model: &ModelRef) -> bool {
        self.provider == model.provider && (self.model_id == model.model || self.id == model.model)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentMode {
    /// As the session's agent.
    Primary,
    /// Only as a subagent another one starts.
    Subagent,
    /// Both.
    All,
}

/// An agent as `GET /api/agent` lists it; the selectable ones are the session's modes.
#[derive(Debug, Clone, PartialEq)]
pub struct Agent {
    /// Its id, which `Session::set_mode` takes, such as `build`.
    pub id: String,
    /// What the picker reads.
    pub name: String,
    /// What OpenCode says about it.
    pub description: Option<String>,
    pub mode: AgentMode,
    /// Whether pickers leave it out.
    pub hidden: bool,
    /// The model it brings, if it has its own.
    pub model: Option<ModelRef>,
}

impl Agent {
    /// The agent in an `Agent.Info` of the API.
    pub fn from_json(value: &Value) -> Option<Agent> {
        Agent::from_info(read(value))
    }

    fn from_info(info: AgentInfo) -> Option<Agent> {
        Some(Agent {
            id: info.id?,
            name: info.name.unwrap_or_default(),
            description: info.description.filter(|d| !d.is_empty()),
            mode: match info.mode.as_deref() {
                Some("subagent") => AgentMode::Subagent,
                Some("all") => AgentMode::All,
                _ => AgentMode::Primary,
            },
            hidden: info.hidden,
            model: info.model.model_ref(),
        })
    }

    /// Whether a session can switch to it.
    pub fn is_selectable(&self) -> bool {
        self.mode != AgentMode::Subagent && !self.hidden
    }
}

/// A provider as `GET /api/provider` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    /// Its id, such as `anthropic`.
    pub id: String,
    /// What the user reads.
    pub name: String,
    /// `auto`, `enabled` or `disabled`.
    pub activation: String,
}

impl Provider {
    /// The provider in a `Provider.Info` of the API.
    pub fn from_json(value: &Value) -> Option<Provider> {
        Provider::from_info(read(value))
    }

    fn from_info(info: ProviderInfo) -> Option<Provider> {
        Some(Provider {
            id: info.id?,
            name: info.name.unwrap_or_default(),
            activation: info.activation.unwrap_or_default(),
        })
    }
}

/// A command as `GET /api/command` lists it, such as `init`, `review` or one of `.opencode/command`;
/// `Session::run_command` runs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// What the user types after `/`.
    pub name: String,
    pub description: Option<String>,
}

impl Command {
    /// The command in a `Command.Info` of the API.
    pub fn from_json(value: &Value) -> Option<Command> {
        Command::from_info(read(value))
    }

    fn from_info(info: CommandInfo) -> Option<Command> {
        Some(Command {
            name: info.name.filter(|n| !n.is_empty())?,
            description: info.description.filter(|d| !d.is_empty()),
        })
    }
}

/// The items of a list answer's `data`, each read as `I` and made by `make`.
fn list<I: DeserializeOwned + Default, T>(result: &Value, make: fn(I) -> Option<T>) -> Vec<T> {
    let listed: Listed<I> = read(result);
    listed.data.unwrap_or_default().0.into_iter().filter_map(make).collect()
}

/// The models of a `GET /api/model` answer.
pub(crate) fn models(result: &Value) -> Vec<Model> {
    list(result, Model::from_info)
}

/// The agents of a `GET /api/agent` answer.
pub(crate) fn agents(result: &Value) -> Vec<Agent> {
    list(result, Agent::from_info)
}

/// The providers of a `GET /api/provider` answer.
pub(crate) fn providers(result: &Value) -> Vec<Provider> {
    list(result, Provider::from_info)
}

/// The commands of a `GET /api/command` answer.
pub(crate) fn commands(result: &Value) -> Vec<Command> {
    list(result, Command::from_info)
}

/// What the server and its session offer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Capabilities {
    /// The release, from `opencode --version`.
    pub version: Option<Version>,
    /// The release the server reports in `GET /api/info`.
    pub server_version: Option<String>,
    pub agents: Vec<Agent>,
    /// The models the configured providers offer.
    pub models: Vec<Model>,
    pub providers: Vec<Provider>,
    /// The commands the `/` menu offers; empty while the server has not listed them.
    pub commands: Vec<Command>,
    /// The model OpenCode uses when nothing else is chosen; `None` when no provider is connected.
    pub default_model: Option<ModelRef>,
    pub agent: Option<String>,
    pub model: Option<ModelRef>,
    pub cwd: Option<PathBuf>,
}

impl Capabilities {
    /// The agents the session can switch to, as modes.
    pub fn modes(&self) -> Vec<&Agent> {
        self.agents.iter().filter(|a| a.is_selectable()).collect()
    }

    /// The session's agent, the mode the UI shows.
    pub fn mode(&self) -> Option<&str> {
        self.agent.as_deref()
    }

    /// The session's model, or OpenCode's default while the session names none.
    pub fn effective_model(&self) -> Option<&ModelRef> {
        self.model.as_ref().or(self.default_model.as_ref())
    }

    /// The session's model as `GET /api/model` describes it.
    pub fn current_model(&self) -> Option<&Model> {
        let model = self.effective_model()?;
        self.models.iter().find(|m| m.is(model))
    }

    /// The variants the session's model offers, which the UI shows as efforts.
    pub fn variants(&self) -> &[String] {
        self.current_model().map(|m| m.variants.as_slice()).unwrap_or_default()
    }

    pub fn variant(&self) -> Option<&str> {
        self.model.as_ref().and_then(|m| m.variant.as_deref())
    }

    /// Whether the session's model takes images; true while OpenCode has not said otherwise.
    pub fn images(&self) -> bool {
        self.current_model()
            .is_none_or(|m| m.input.is_empty() || m.input.iter().any(|i| i == "image"))
    }

    /// The tokens the session's model holds.
    pub fn context_size(&self) -> Option<u64> {
        self.current_model().and_then(|m| m.context)
    }

    /// Whether a turn can run: some provider offers a model.
    pub fn signed_in(&self) -> bool {
        self.default_model.is_some() || !self.models.is_empty()
    }

    /// OpenCode's settings as an ACP agent's: its agents as modes, the model and the model's variants as options.
    pub fn settings(&self) -> ide_thread::Capabilities {
        use ide_thread::{Category, ConfigOption, Mode, OptionChoice, OptionValue};
        use splat_i18n::t;
        let choice = |value: String, name: String| OptionChoice {
            value,
            name,
            description: None,
            group: None,
        };
        let select = |id: &str, name: &str, category, current: String, choices: Vec<OptionChoice>| ConfigOption {
            id: id.into(),
            name: name.into(),
            description: None,
            category,
            value: OptionValue::Select { current, choices },
        };
        let mut options = Vec::new();
        let models: Vec<OptionChoice> = (self.models.iter())
            .filter(|m| m.enabled)
            .map(|m| {
                let id = format!("{}/{}", m.provider, m.model_id);
                choice(id.clone(), if m.name.is_empty() { id } else { m.name.clone() })
            })
            .collect();
        if !models.is_empty() {
            let current = (self.effective_model())
                .map(|m| format!("{}/{}", m.provider, m.model))
                .unwrap_or_default();
            options.push(select("model", t("Modell"), Category::Model, current, models));
        }
        if !self.variants().is_empty() {
            // Without a variant OpenCode takes the model's own default, which the picker offers by name.
            let variants = std::iter::once(choice(String::new(), t("Standard").into()))
                .chain(self.variants().iter().map(|v| choice(v.clone(), v.clone())))
                .collect();
            let current = self.variant().unwrap_or_default().to_string();
            options.push(select(
                "effort",
                t("Aufwand"),
                Category::ThoughtLevel,
                current,
                variants,
            ));
        }
        let modes = (self.modes().into_iter())
            .map(|agent| Mode {
                id: agent.id.clone(),
                name: if agent.name.is_empty() {
                    agent.id.clone()
                } else {
                    agent.name.clone()
                },
                description: agent.description.clone(),
            })
            .collect();
        ide_thread::Capabilities {
            agent: Some((
                crate::AGENT.to_string(),
                Some("OpenCode".to_string()),
                self.server_version.clone().unwrap_or_default(),
            )),
            load_session: true,
            images: self.images(),
            modes,
            mode: self.mode().map(str::to_string),
            options,
            ..ide_thread::Capabilities::default()
        }
    }

    /// Learns the agent, model and folder of a `Session.Info`.
    pub(crate) fn learn_session(&mut self, info: &Value) {
        let info: SessionSettings = read(info);
        if let Some(agent) = info.agent {
            self.agent = Some(agent);
        }
        if let Some(model) = info.model.model_ref() {
            self.model = Some(model);
        }
        if let Some(dir) = info.location.directory {
            self.cwd = Some(PathBuf::from(dir));
        }
    }

    pub(crate) fn learn_info(&mut self, info: &Value) {
        self.server_version = ide_agent_core::json::text(info, "version");
    }

    pub(crate) fn learn_agents(&mut self, result: &Value) {
        self.agents = agents(result);
    }

    pub(crate) fn learn_models(&mut self, result: &Value) {
        self.models = models(result).into_iter().filter(|m| m.enabled).collect();
    }

    pub(crate) fn learn_providers(&mut self, result: &Value) {
        self.providers = providers(result);
    }

    pub(crate) fn learn_commands(&mut self, result: &Value) {
        self.commands = commands(result);
    }

    pub(crate) fn learn_default(&mut self, result: &Value) {
        let answer: crate::json::Data<Option<DefaultModel>> = read(result);
        self.default_model = answer.data.and_then(|m| {
            Some(ModelRef {
                provider: m.provider_id?,
                model: m.model_id.or(m.id)?,
                variant: None,
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caps() -> Capabilities {
        let mut caps = Capabilities::default();
        caps.learn_models(&json!({"data": [
            {"id": "claude-sonnet-4", "modelID": "claude-sonnet-4", "providerID": "anthropic", "name": "Sonnet",
             "capabilities": {"tools": true, "input": ["text", "image"], "output": ["text"]},
             "variants": [{"id": "high"}, {"id": "max"}], "limit": {"context": 200000, "output": 64000},
             "status": "active", "enabled": true},
            {"id": "gpt-x", "modelID": "gpt-x", "providerID": "openai", "name": "X",
             "capabilities": {"tools": true, "input": ["text"], "output": ["text"]}, "variants": [],
             "limit": {"context": 0, "output": 0}, "status": "beta", "enabled": true},
            {"id": "off", "modelID": "off", "providerID": "openai", "name": "Off", "capabilities": {},
             "variants": [], "limit": {"context": 1, "output": 1}, "status": "active", "enabled": false}]}));
        caps
    }

    #[test]
    fn the_session_model_offers_its_variants_and_says_whether_it_takes_images() {
        let mut caps = caps();
        assert_eq!(caps.models.len(), 2, "a disabled model is left out");
        assert!(caps.signed_in());
        caps.learn_default(&json!({"data": {"id": "gpt-x", "modelID": "gpt-x", "providerID": "openai"}}));
        assert!(!caps.images());
        assert_eq!(caps.context_size(), None);
        caps.learn_session(
            &json!({"agent": "plan", "model": {"providerID": "anthropic", "id": "claude-sonnet-4",
            "variant": "high"}, "location": {"directory": "/w"}}),
        );
        assert_eq!(caps.variants(), ["high", "max"]);
        assert_eq!(caps.variant(), Some("high"));
        assert!(caps.images());
        assert_eq!(caps.context_size(), Some(200000));
        assert_eq!(caps.mode(), Some("plan"));
        assert_eq!(caps.current_model().unwrap().reference(), "anthropic/claude-sonnet-4");
    }

    #[test]
    fn subagents_and_hidden_agents_are_no_modes() {
        let mut caps = Capabilities::default();
        caps.learn_agents(&json!({"data": [
            {"id": "build", "name": "build", "mode": "primary", "hidden": false},
            {"id": "general", "name": "general", "mode": "subagent", "hidden": false},
            {"id": "title", "name": "title", "mode": "primary", "hidden": true},
            {"id": "docs", "name": "docs", "mode": "all", "hidden": false, "description": "Writes docs",
             "model": {"providerID": "openai", "id": "gpt-x"}}]}));
        let modes: Vec<&str> = caps.modes().iter().map(|a| a.id.as_str()).collect();
        assert_eq!(modes, ["build", "docs"]);
        assert_eq!(caps.agents[3].model.as_ref().unwrap().id(), "openai/gpt-x");
        assert!(!caps.signed_in());
    }

    #[test]
    fn commands_keep_their_name_and_description() {
        let mut caps = Capabilities::default();
        caps.learn_commands(&json!({"location": {"directory": "/w"}, "data": [
            {"name": "init", "description": "create/update AGENTS.md"},
            {"name": "hello"},
            {"name": ""},
            {"description": "no name"}]}));
        assert_eq!(
            caps.commands,
            [
                Command {
                    name: "init".into(),
                    description: Some("create/update AGENTS.md".into())
                },
                Command {
                    name: "hello".into(),
                    description: None
                }
            ]
        );
    }

    #[test]
    fn a_model_reference_splits_at_its_first_slash() {
        let model = ModelRef::parse("openrouter/meta/llama").unwrap();
        assert_eq!(
            (model.provider.as_str(), model.model.as_str()),
            ("openrouter", "meta/llama")
        );
        assert_eq!(model.id(), "openrouter/meta/llama");
        assert_eq!(ModelRef::parse("nomodel"), None);
        assert_eq!(ModelRef::parse("/x"), None);
        let with = ModelRef {
            variant: Some("high".into()),
            ..model
        };
        assert_eq!(ModelRef::from_json(&with.json()), Some(with));
    }
}
