//! The model and reasoning effort of a server session as the iPhone shows and switches them (`Action::Configure`),
//! listed as the Mac's model pill lists them: Claude's from what its CLI offers, an ACP agent's from its settings,
//! whose ids join the setting and its value as the app's do. The permission modes come along (`modes`) and switch the
//! same way (`Action::SetMode`); the server starts its next sessions of that agent in the last one switched.

use ide_companion::{ModeChoice, Setting, ThreadView};
use ide_server_agents::sessions;
use ide_session::modes::PLAN_PLUS;
use ide_session::{Command, HandleCall, HandleReply, Offer, Reply as SessionReply};
use ide_thread::actor::Actor;
use ide_thread::{Capabilities, ConfigOption, OptionValue, Thread};
use splat_i18n::t;

use super::Host;
use super::outcome::{Handled, refused, took_by, unknown};

/// What joins an ACP setting's id and its value's in a choice's id.
const JOIN: char = '\u{1f}';
/// The value of the model entry Claude's CLI runs when none was chosen.
const CLAUDE_DEFAULT: &str = "default";
/// The efforts Claude takes where its CLI names none for the model.
const CLAUDE_EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Offered {
    pub(crate) model: Option<Setting>,
    pub(crate) effort: Option<Setting>,
    pub(crate) models: Vec<Setting>,
    pub(crate) efforts: Vec<Setting>,
    pub(crate) modes: Vec<ModeChoice>,
    /// The choices are an ACP agent's settings.
    pub(crate) acp: bool,
}

impl Offered {
    pub(crate) fn fill(self, view: &mut ThreadView) {
        view.model = self.model;
        view.effort = self.effort;
        view.models = self.models;
        view.efforts = self.efforts;
        view.modes = self.modes;
    }
}

fn setting(id: &str, label: &str) -> Setting {
    Setting {
        id: id.to_owned(),
        label: label.to_owned(),
    }
}

/// What session `agent` runs with and offers, with the modes its client's tab reports where one shows it; a released
/// session offers what it offered when it was released.
pub(crate) fn offered(hub: &dyn Host, agent: &sessions::Agent) -> Offered {
    let (id, thread) = (agent.id, &agent.thread);
    let client = super::behind::client_modes(hub, agent);
    if let Some(SessionReply::Offer(Some(offer))) = sessions::command(hub.agents(), id, Command::Offer) {
        let mut offered = of_claude(&offer, thread);
        offered.modes = client.unwrap_or_else(|| super::modes::of_claude(thread));
        return offered;
    }
    if let Some(SessionReply::Settings(Some(caps))) = sessions::command(hub.agents(), id, Command::Settings) {
        let mut offered = of_acp(&caps);
        offered.modes = client.unwrap_or_else(|| super::modes::of_acp(thread, &caps));
        return offered;
    }
    Offered {
        modes: client.unwrap_or_default(),
        ..current(thread)
    }
}

/// The ids of the modes `agent` runs in now, more than one where it has several kinds of them.
pub fn modes_now(hub: &dyn Host, agent: &sessions::Agent) -> Vec<String> {
    let modes = offered(hub, agent).modes.into_iter();
    modes.filter(|mode| mode.checked).map(|mode| mode.id).collect()
}

/// The model and effort `thread` names, without choices, as for a session whose agent offers none.
pub(crate) fn current(thread: &Thread) -> Offered {
    Offered {
        model: thread.model().map(|model| setting(model, model)),
        effort: thread
            .effort()
            .map(|effort| setting(effort, &ide_session::words::effort_name(effort))),
        ..Offered::default()
    }
}

pub(crate) fn of_claude(offer: &Offer, thread: &Thread) -> Offered {
    let current = thread.model();
    let models: Vec<Setting> = (offer.models.iter())
        .map(|model| setting(&model.value, &model.name))
        .collect();
    // The running model's id is the full one, an offer's often its alias, such as `opus`.
    let chosen = match current {
        Some(current) => (offer.models.iter())
            .find(|model| model.value == current)
            .or_else(|| (offer.models.iter()).find(|model| !model.value.is_empty() && current.contains(&model.value))),
        // Before its first turn names it, a session runs the entry Claude's `initialize` calls its default.
        None => (offer.models.iter()).find(|model| model.value == CLAUDE_DEFAULT),
    };
    let levels: Vec<String> = chosen
        .map(|model| model.efforts.clone())
        .filter(|levels| !levels.is_empty())
        .unwrap_or_else(|| CLAUDE_EFFORTS.map(str::to_owned).to_vec());
    let effort_of = |level: &str| setting(level, &ide_session::words::effort_name(level));
    Offered {
        model: match (chosen, current) {
            (Some(model), _) => Some(setting(&model.value, &model.name)),
            (None, Some(current)) => Some(setting(current, current)),
            (None, None) => None,
        },
        effort: thread.effort().map(effort_of),
        models,
        efforts: levels.iter().map(|level| effort_of(level)).collect(),
        modes: Vec::new(),
        acp: false,
    }
}

pub(crate) fn of_acp(caps: &Capabilities) -> Offered {
    let list = |option: Option<&ConfigOption>| -> (Option<Setting>, Vec<Setting>) {
        let Some(option) = option else {
            return (None, Vec::new());
        };
        let OptionValue::Select { current, choices } = &option.value else {
            return (None, Vec::new());
        };
        let of = |value: &str, name: &str| {
            setting(
                &format!("{}{JOIN}{value}", option.id),
                &ide_session::words::choice(option, value, name),
            )
        };
        let all: Vec<Setting> = choices.iter().map(|choice| of(&choice.value, &choice.name)).collect();
        let chosen = match choices.iter().find(|choice| choice.value == *current) {
            Some(choice) => Some(of(&choice.value, &choice.name)),
            None => (!current.is_empty()).then(|| of(current, current)),
        };
        (chosen, all)
    };
    let (model, models) = list(caps.model());
    let (effort, efforts) = list(caps.thought_level());
    Offered {
        model,
        effort,
        models,
        efforts,
        modes: Vec::new(),
        acp: true,
    }
}

/// Has session `id` run with `model` and `effort` for `by`, ids the iPhone read from [`offered`]; `None` keeps what it runs
/// with, one no longer offered is refused.
pub(crate) fn configure(hub: &dyn Host, id: u64, (model, effort): (Option<&str>, Option<&str>), by: &Actor) -> Handled {
    let Some(agent) = sessions::agent(hub.agents(), id) else {
        return refused(t("Die Sitzung gibt es auf dem Server nicht mehr."));
    };
    let offered = offered(hub, &agent);
    let fits =
        |wanted: Option<&str>, among: &[Setting]| wanted.is_none_or(|wanted| among.iter().any(|s| s.id == wanted));
    if !fits(model, &offered.models) || !fits(effort, &offered.efforts) {
        return refused(t("Der Agent bietet diese Wahl nicht mehr an."));
    }
    for (wanted, is_effort) in [(model, false), (effort, true)] {
        let Some(wanted) = wanted else { continue };
        let applied = |reply: &SessionReply| matches!(reply, SessionReply::Applied(Ok(())));
        let took = if offered.acp {
            let Some((option, value)) = wanted.split_once(JOIN) else {
                return refused(t("Der Agent bietet diese Wahl nicht mehr an."));
            };
            let command = Command::SetOption {
                option: option.to_owned(),
                value: value.to_owned(),
            };
            took_by(sessions::ask_command(hub.agents(), id, command, by), applied)
        } else {
            let command = match is_effort {
                true => Command::SetEffort(Some(wanted.to_owned())),
                false => Command::SetModel(wanted.to_owned().into()),
            };
            took_by(sessions::ask_command(hub.agents(), id, command, by), applied)
        };
        // A switch whose answer did not come is unclear rather than refused, as it may have taken effect.
        if took != Handled::Done {
            return took;
        }
    }
    Handled::Done
}

/// Has session `id`, which no client shows, run in `mode` for `by`, one it offers.
pub(crate) fn set_mode(hub: &dyn Host, id: u64, mode: &str, by: &Actor) -> Handled {
    if mode == PLAN_PLUS {
        return refused(t("Dafür muss Dango auf dem Mac geöffnet sein."));
    }
    let Some(agent) = sessions::agent(hub.agents(), id) else {
        return refused(t("Die Sitzung gibt es auf dem Server nicht mehr."));
    };
    // A released session offers none, so it is refused here without waking it.
    let offered = offered(hub, &agent);
    if !offered
        .modes
        .iter()
        .any(|offered| offered.id == mode && offered.enabled)
    {
        return refused(t("Der Agent bietet diese Wahl nicht mehr an."));
    }
    let taken = if offered.acp {
        let command = Command::SetMode(mode.to_owned());
        took_by(sessions::ask_command(hub.agents(), id, command, by), |reply| {
            matches!(reply, SessionReply::Applied(Ok(())))
        })
    } else {
        // Claude answers once it switched, so only then is the mode the session's.
        match sessions::ask_handle(hub.agents(), id, HandleCall::SetPermissionMode(mode.to_owned())) {
            sessions::HandleAsked::Reply(HandleReply::Done) => Handled::Done,
            sessions::HandleAsked::Unknown => unknown(),
            sessions::HandleAsked::Reply(_) | sessions::HandleAsked::NotRun => {
                refused(t("Der Agent hat den Befehl nicht angenommen."))
            }
        }
    };
    // Only a mode the agent confirmed starts the next sessions; one still open is not remembered.
    if taken == Handled::Done {
        hub.tabs()
            .remember_mode(&crate::catalogue::key(agent.thread.agent()), mode);
    }
    taken
}

#[cfg(test)]
mod tests {
    use ide_session::ModelChoice;
    use ide_thread::{Category, OptionChoice, ThreadId, Update};

    use super::*;

    fn choice(value: &str, name: &str) -> OptionChoice {
        OptionChoice {
            value: value.into(),
            name: name.into(),
            description: None,
            group: None,
        }
    }

    #[test]
    fn claude_offers_its_cli_s_models_and_the_running_model_s_efforts() {
        let offer = Offer {
            models: vec![
                ModelChoice {
                    value: "opus".into(),
                    name: "Opus".into(),
                    description: String::new(),
                    efforts: vec!["low".into(), "high".into()],
                },
                ModelChoice {
                    value: "sonnet".into(),
                    name: "Sonnet".into(),
                    description: String::new(),
                    efforts: Vec::new(),
                },
            ],
            ..Offer::default()
        };
        let mut thread = Thread::new(ThreadId::from("t"), "claude", "/w");
        thread.apply(Update::Model("claude-opus-4-5".into()));
        let offered = of_claude(&offer, &thread);
        assert_eq!(offered.model, Some(setting("opus", "Opus")));
        assert_eq!(offered.models.len(), 2);
        let levels: Vec<&str> = offered.efforts.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(levels, ["low", "high"]);
        assert!(!offered.acp);
        let unknown = of_claude(&Offer::default(), &Thread::new(ThreadId::from("u"), "claude", "/w"));
        assert_eq!(unknown.model, None);
        assert_eq!(unknown.efforts.len(), CLAUDE_EFFORTS.len());
    }

    #[test]
    fn an_acp_agent_offers_its_model_and_thought_settings_under_joined_ids() {
        let option = |id: &str, category, current: &str, choices| ConfigOption {
            id: id.into(),
            name: id.into(),
            description: None,
            category,
            value: OptionValue::Select {
                current: current.into(),
                choices,
            },
        };
        let caps = Capabilities {
            options: vec![
                option(
                    "model",
                    Category::Model,
                    "gpt",
                    vec![choice("gpt", "GPT"), choice("mini", "Mini")],
                ),
                option("effort", Category::ThoughtLevel, "high", vec![choice("high", "High")]),
            ],
            ..Capabilities::default()
        };
        let offered = of_acp(&caps);
        assert_eq!(offered.model.map(|s| s.id), Some(format!("model{JOIN}gpt")));
        assert_eq!(offered.models.len(), 2);
        assert_eq!(offered.effort.map(|s| s.id), Some(format!("effort{JOIN}high")));
        assert!(offered.acp);
        let mut off_list = caps.clone();
        off_list.options[0].value = OptionValue::Select {
            current: "gpt-5-preview".into(),
            choices: vec![choice("gpt", "GPT")],
        };
        let offered = of_acp(&off_list);
        assert_eq!(
            offered.model,
            Some(setting(&format!("model{JOIN}gpt-5-preview"), "gpt-5-preview")),
            "the running model shows though the agent does not list it"
        );
    }

    #[test]
    fn a_claude_session_before_its_first_turn_shows_the_default_entry() {
        let offer = Offer {
            models: vec![ModelChoice {
                value: "default".into(),
                name: "Default (recommended)".into(),
                description: String::new(),
                efforts: Vec::new(),
            }],
            ..Offer::default()
        };
        let fresh = Thread::new(ThreadId::from("f"), "claude", "/w");
        assert_eq!(
            of_claude(&offer, &fresh).model,
            Some(setting("default", "Default (recommended)"))
        );
        let mut named = fresh.clone();
        named.apply(Update::Model("claude-sonnet-4-5".into()));
        named.apply(Update::Effort(Some("high".into())));
        let current = current(&named);
        assert_eq!(current.model, Some(setting("claude-sonnet-4-5", "claude-sonnet-4-5")));
        assert_eq!(current.effort.map(|effort| effort.id).as_deref(), Some("high"));
        assert!(current.models.is_empty());
    }
}
