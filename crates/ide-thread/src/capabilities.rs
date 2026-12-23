//! What an agent offered when the connection started and what its session offers since: sign-in methods, prompt
//! content, modes, configuration options such as the model, and commands. Only what the agent said is here; nothing
//! is assumed, and extension fields the app does not read are kept as text to be shown. Each connection fills it from
//! its own protocol.

use ide_core::json::{As, List, Maybe, NameValue, named_fields};
use ide_core::unknown::{Unknown, keeps_unknown, readable};
use serde::{Deserialize, Serialize};

/// How the agent signs in in a terminal: its arguments and variables for its environment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalSignIn {
    /// The arguments the agent runs with.
    pub args: Vec<String>,
    #[serde(with = "As::<List<NameValue>>")]
    pub env: Vec<(String, String)>,
}

/// A way to sign in to the agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthMethod {
    /// The agent's id for it.
    pub id: String,
    /// The name shown.
    pub name: String,
    pub description: Option<String>,
    /// For a sign-in in a terminal, how to run it; `None` when the agent signs in by itself, such as through the
    /// browser.
    pub terminal: Option<TerminalSignIn>,
}

/// A mode of the session, such as one asking before each edit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mode {
    /// The agent's id for it.
    pub id: String,
    /// The name shown.
    pub name: String,
    pub description: Option<String>,
}

/// What a configuration option is about, as the agent classes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum Category {
    Mode,
    Model,
    /// A setting of the model.
    ModelConfig,
    /// How much the model thinks.
    ThoughtLevel,
    /// A class this build does not know, by the agent's name.
    Other(String),
    /// No class given.
    None,
    /// A class a newer version added.
    #[serde(skip)]
    Unknown(Unknown),
}

keeps_unknown!(Category);

/// One value a select option can take.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionChoice {
    /// The agent's id for it.
    pub value: String,
    /// The name shown.
    pub name: String,
    pub description: Option<String>,
    /// The group it is listed under, when the agent groups the choices.
    pub group: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum OptionValue {
    /// One of a list.
    Select {
        current: String,
        choices: Vec<OptionChoice>,
    },
    Bool(bool),
    /// A kind of setting a newer version added, which cannot be changed here.
    #[serde(skip)]
    Unknown(Unknown),
}

keeps_unknown!(OptionValue);

/// A setting of the session the agent lets the user change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigOption {
    /// The agent's id for it.
    pub id: String,
    /// The name shown.
    pub name: String,
    pub description: Option<String>,
    pub category: Category,
    pub value: OptionValue,
}

impl ConfigOption {
    /// The agent's id of the value in use, empty where this version cannot read it.
    pub fn current_value(&self) -> String {
        match &self.value {
            OptionValue::Select { current, .. } => current.clone(),
            OptionValue::Bool(on) => on.to_string(),
            OptionValue::Unknown(_) => String::new(),
        }
    }

    /// The name of the value in use.
    pub fn current_name(&self) -> String {
        match &self.value {
            OptionValue::Select { current, choices } => choices
                .iter()
                .find(|c| c.value == *current)
                .map_or_else(|| current.clone(), |c| c.name.clone()),
            OptionValue::Bool(on) => on.to_string(),
            OptionValue::Unknown(_) => String::new(),
        }
    }
}

/// A command the agent offers, typed as `/name`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlashCommand {
    /// Its name without the slash.
    pub name: String,
    pub description: String,
    /// What the input after the name should be, when it takes one.
    pub hint: Option<String>,
}

named_fields! {
    /// An agent's name, the one it shows and its version.
    Program { name: String, title: Option<String>, version: String }
}

/// What the agent and its session offer.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Capabilities {
    /// The protocol version agreed on.
    pub protocol_version: Option<u16>,
    /// The agent's name, title and version, as it reports them.
    #[serde(default, with = "As::<Maybe<Program>>")]
    pub agent: Option<(String, Option<String>, String)>,
    pub load_session: bool,
    pub list_sessions: bool,
    /// Whether a session can be resumed without replaying it.
    pub resume_session: bool,
    pub images: bool,
    pub audio: bool,
    /// Whether prompts may embed the content of files.
    pub embedded_context: bool,
    /// Whether MCP servers over HTTP can be handed over.
    pub mcp_http: bool,
    /// Whether MCP servers over server-sent events can be handed over.
    pub mcp_sse: bool,
    /// Whether the agent signs out on request (`logout`).
    pub logout: bool,
    /// Whether a session can be forked (`session/fork`, unstable).
    pub fork: bool,
    /// Whether a session can be closed without ending the agent (`session/close`).
    pub close: bool,
    pub auth_methods: Vec<AuthMethod>,
    pub modes: Vec<Mode>,
    pub mode: Option<String>,
    #[serde(deserialize_with = "readable")]
    pub options: Vec<ConfigOption>,
    pub commands: Vec<SlashCommand>,
    /// Extension fields the app does not read, as name and JSON text.
    #[serde(with = "As::<List<NameValue>>")]
    pub unknown: Vec<(String, String)>,
}

impl Capabilities {
    /// The setting that chooses the model, when the agent offers one.
    pub fn model(&self) -> Option<&ConfigOption> {
        self.options.iter().find(|o| o.category == Category::Model)
    }

    /// The setting that chooses how much the model thinks, when the agent offers one.
    pub fn thought_level(&self) -> Option<&ConfigOption> {
        self.options.iter().find(|o| o.category == Category::ThoughtLevel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn option(id: &str, category: Category, current: &str) -> ConfigOption {
        ConfigOption {
            id: id.into(),
            name: id.into(),
            description: None,
            category,
            value: OptionValue::Select {
                current: current.into(),
                choices: vec![OptionChoice {
                    value: "deep".into(),
                    name: "Deep".into(),
                    description: None,
                    group: Some("Slow ones".into()),
                }],
            },
        }
    }

    #[test]
    fn the_model_and_thought_level_are_found_by_their_category() {
        let caps = Capabilities {
            options: vec![
                option("effort", Category::ThoughtLevel, "high"),
                option("model", Category::Model, "deep"),
            ],
            ..Capabilities::default()
        };
        let model = caps.model().unwrap();
        assert_eq!(
            (model.current_value(), model.current_name()),
            ("deep".into(), "Deep".into())
        );
        let effort = caps.thought_level().unwrap();
        assert_eq!(effort.current_name(), "high", "a value without a choice shows its id");
    }

    #[test]
    fn a_switch_reads_as_on_or_off() {
        let switch = ConfigOption {
            value: OptionValue::Bool(true),
            ..option("fast", Category::ModelConfig, "")
        };
        assert_eq!(
            (switch.current_value(), switch.current_name()),
            ("true".into(), "true".into())
        );
    }
}
