//! What the agent tab keeps in the app (phase 15 E204): the size of its text and the agents' last picks in the
//! settings, the tab as a stored layout keeps it, the MCP servers an ACP agent gets with the user's own list and its
//! secret values (R42), and dictation into its composer.

use std::path::Path;

use ide_acp::mcp::{McpOrigin, McpServerSpec, McpTransport};
use ide_core::explain::Explained;
use ide_core::mcp_servers::{self, SWITCHED_OFF, StoredMcpServer, USER_SERVERS, secret_account};
use ide_core::settings::{Declared, Key, Settings, Sharing, State, remembered};
use ide_session::manage::McpStore;
use ide_session::manage::model::{Blocked, McpDraft, Transport};
use serde_json::{Value, json};

/// The size of running text in the agent tabs, in points; the other sizes of their text follow it.
pub(crate) const CHAT_FONT_SIZE: Key<f64> = Key::user("chatFontSize", Sharing::Shared, || ide_ui_agent::CHAT_FONT_SIZE);

/// The settings of the agent tabs, for the registry of every setting.
pub(crate) const SETTINGS: &[Declared] = &[CHAT_FONT_SIZE.declared()];

/// Takes the text size from the settings when the settings `names` that changed include it.
pub(crate) fn settings_changed(names: &[String]) {
    if names.iter().any(|name| name == CHAT_FONT_SIZE.declared().name) {
        ide_ui_agent::set_text_size(Settings::load_user().get(&CHAT_FONT_SIZE));
    }
}

/// An agent tab as the window's layout keeps it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub(crate) struct KeptAgent(pub(crate) ide_ui_agent::KeptSession);

impl ide_core::layout::Kind for KeptAgent {
    const NAME: &'static str = "agent";
}

/// What the user picked last for the agent with the id `agent`.
pub(crate) fn choice(agent: &str) -> ide_ui_agent::AgentChoice {
    let kept = State::load_user()
        .get(&remembered::AGENT_CHOICES)
        .remove(agent)
        .unwrap_or_default();
    ide_ui_agent::AgentChoice {
        model: kept.model,
        effort: kept.effort,
        mode: kept.mode,
    }
}

/// Keeps `choice` as what the user picked last for the agent with the id `agent`.
pub(crate) fn remember_choice(agent: &str, choice: ide_ui_agent::AgentChoice) {
    let mut state = State::load_user();
    let mut choices = state.get(&remembered::AGENT_CHOICES);
    choices.insert(
        agent.to_string(),
        ide_core::settings::AgentChoice {
            model: choice.model,
            effort: choice.effort,
            mode: choice.mode,
        },
    );
    if let Err(error) = state.set(&remembered::AGENT_CHOICES, &choices) {
        crate::diag::report("remembering an agent's model and mode", &error);
    }
}

/// Keeps the models Claude Code offers, for the settings, unless they are what is kept already.
pub(crate) fn learned_models(agent: &str, models: &[ide_session::ModelChoice]) {
    if agent != ide_session::agents::CLAUDE || models.is_empty() {
        return;
    }
    let models: Vec<ide_core::settings::KnownModel> = models
        .iter()
        .map(|m| ide_core::settings::KnownModel {
            value: m.value.clone(),
            efforts: m.efforts.clone(),
        })
        .collect();
    let mut state = State::load_user();
    if state.get(&remembered::CLAUDE_MODELS) == models {
        return;
    }
    if let Err(error) = state.set(&remembered::CLAUDE_MODELS, &models) {
        crate::diag::report("remembering Claude's models", &error);
    }
}

/// Whether the app refuses to trust `folder` at all, as one too broad to be a project.
pub(crate) fn refuses_trust(folder: &Path) -> bool {
    ide_project::TrustStore::open().refuses(folder)
}

/// The app's store of the MCP servers an ACP agent gets: the switched-off project servers and the user's own list in
/// the user's state, the secret values of the list in the store of secrets.
pub(crate) struct AppMcpStore;

impl McpStore for AppMcpStore {
    fn switched_off(&self) -> Vec<String> {
        State::load_user().get(&SWITCHED_OFF)
    }

    fn set_switched_off(&self, off: &[String]) -> Result<(), Explained> {
        State::load_user()
            .set(&SWITCHED_OFF, &off.to_vec())
            .map_err(|e| Explained::of(&e))
    }

    fn user_servers(&self) -> Vec<McpServerSpec> {
        let store = ide_ui_agent::own_agent::secrets();
        let users = State::load_user().get(&USER_SERVERS);
        (users.iter())
            .map(|stored| {
                let secrets = store
                    .get(&secret_account(&stored.name))
                    .ok()
                    .flatten()
                    .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                    .unwrap_or(Value::Null);
                handed(mcp_servers::user_server(stored, &secrets))
            })
            .collect()
    }

    fn toggle_user(&self, name: &str, enabled: bool) -> Option<Result<(), Explained>> {
        let mut state = State::load_user();
        let mut users = state.get(&USER_SERVERS);
        let user = users.iter_mut().find(|s| s.name == name)?;
        user.disabled = !enabled;
        Some(state.set(&USER_SERVERS, &users).map_err(|e| Explained::of(&e)))
    }

    fn adds(&self) -> Blocked {
        None
    }

    fn add(&self, draft: &McpDraft) -> Result<(), Explained> {
        let mut state = State::load_user();
        let mut users = state.get(&USER_SERVERS);
        if users.iter().any(|s| s.name == draft.name) {
            return Err(Explained(
                splat_i18n::t("Einen Server mit diesem Namen gibt es schon.").to_string(),
            ));
        }
        let (command, args) = draft
            .command
            .split_first()
            .map_or((String::new(), Vec::new()), |(c, a)| (c.clone(), a.to_vec()));
        let object = |pairs: &[(String, String)]| -> serde_json::Map<String, Value> {
            pairs.iter().map(|(k, v)| (k.clone(), Value::from(v.clone()))).collect()
        };
        let secrets = json!({ "env": object(&draft.env), "headers": object(&draft.headers) });
        ide_ui_agent::own_agent::secrets()
            .set(&secret_account(&draft.name), &secrets.to_string())
            .map_err(|e| Explained::of(&e))?;
        users.push(StoredMcpServer {
            name: draft.name.clone(),
            transport: Some(match draft.transport {
                Transport::Stdio => mcp_servers::McpTransport::Stdio,
                Transport::Http => mcp_servers::McpTransport::Http,
                Transport::Sse => mcp_servers::McpTransport::Sse,
            }),
            command,
            args,
            url: draft.url.clone(),
            env: draft.env.iter().map(|(k, _)| k.clone()).collect(),
            headers: draft.headers.iter().map(|(k, _)| k.clone()).collect(),
            disabled: false,
        });
        state.set(&USER_SERVERS, &users).map_err(|e| Explained::of(&e))
    }

    fn remove(&self, name: &str) -> Result<(), Explained> {
        let mut state = State::load_user();
        let mut users = state.get(&USER_SERVERS);
        users.retain(|s| s.name != name);
        state.set(&USER_SERVERS, &users).map_err(|e| Explained::of(&e))?;
        ide_ui_agent::own_agent::secrets()
            .delete(&secret_account(name))
            .map_err(|e| Explained::of(&e))
    }
}

/// `server` of the user's state as the ACP session hands it over.
fn handed(server: mcp_servers::McpServerSpec) -> McpServerSpec {
    McpServerSpec {
        name: server.name,
        transport: match server.transport {
            mcp_servers::McpTransport::Stdio => McpTransport::Stdio,
            mcp_servers::McpTransport::Http => McpTransport::Http,
            mcp_servers::McpTransport::Sse => McpTransport::Sse,
        },
        command: server.command,
        args: server.args,
        url: server.url,
        env: server.env,
        headers: server.headers,
        origin: match server.origin {
            mcp_servers::McpOrigin::Project => McpOrigin::Project,
            mcp_servers::McpOrigin::User => McpOrigin::User,
        },
        enabled: server.enabled,
    }
}

/// Dictation into a composer through lowspeak (E13).
#[cfg(feature = "dictation")]
pub(crate) mod dictation {
    use std::rc::Rc;

    use objc2::MainThreadMarker;
    use objc2::rc::Retained;
    use objc2_app_kit::NSTextView;

    /// The composer a dictation goes into, which shows a notice in its workspace once it closed.
    struct Composer(Rc<dyn Fn(&str) -> bool>);

    impl ide_ui_dictation::DictationField for Composer {
        fn notice(&self, text: &str) -> bool {
            (self.0)(text)
        }
    }

    /// A microphone for a composer.
    pub(crate) fn mic(mtm: MainThreadMarker) -> ide_ui_agent::Dictation {
        let mic = ide_ui_dictation::mic(mtm, 13.0);
        ide_ui_agent::Dictation {
            view: Retained::into_super(mic.view.clone()),
            button: Retained::into_super(Retained::into_super(mic.button.clone())),
            line: ide_ui_dictation::line(mtm),
            kept: Box::new(mic),
        }
    }

    /// Has `dictation` go into `text`.
    pub(crate) fn into(dictation: &ide_ui_agent::Dictation, text: &NSTextView, notice: Rc<dyn Fn(&str) -> bool>) {
        if let Some(mic) = dictation.kept.downcast_ref::<ide_ui_dictation::Mic>() {
            ide_ui_dictation::register(Rc::new(Composer(notice)), text, mic, &dictation.line);
        }
    }

    /// Ends a dictation into `text`; whether one ran.
    pub(crate) fn cancel(text: &NSTextView) -> bool {
        ide_ui_dictation::cancel_in(text)
    }
}
