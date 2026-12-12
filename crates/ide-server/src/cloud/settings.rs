//! The model and reasoning effort of a server session as the iPhone shows and switches them (`Action::Configure`),
//! listed as the Mac's model pill lists them: Claude's from what its CLI offers, an ACP agent's from its settings,
//! whose ids join the setting and its value as the app's do.

use ide_companion::{Setting, ThreadView};
use ide_session::{Command, HandleCall, Offer, Reply as SessionReply};
use ide_thread::{Capabilities, ConfigOption, OptionValue, Thread};
use splat_i18n::t;

use super::carry::{Handled, refused};
use super::state;
use crate::hub::Hub;

/// What joins an ACP setting's id and its value's in a choice's id.
const JOIN: char = '\u{1f}';
/// The efforts Claude takes where its CLI names none for the model.
const CLAUDE_EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// What a session runs with and offers.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Offered {
    pub(crate) model: Option<Setting>,
    pub(crate) effort: Option<Setting>,
    pub(crate) models: Vec<Setting>,
    pub(crate) efforts: Vec<Setting>,
    /// The choices are an ACP agent's settings.
    acp: bool,
}

impl Offered {
    /// Lays the choices onto `view`.
    pub(crate) fn fill(self, view: &mut ThreadView) {
        view.model = self.model;
        view.effort = self.effort;
        view.models = self.models;
        view.efforts = self.efforts;
    }
}

fn setting(id: &str, label: &str) -> Setting {
    Setting {
        id: id.to_owned(),
        label: label.to_owned(),
    }
}

/// What session `id`, whose thread is `thread`, runs with and offers; a released session offers nothing until it runs
/// again, only the model its thread names.
pub(crate) fn offered(hub: &Hub, id: u64, thread: &Thread) -> Offered {
    if let Some(SessionReply::Offer(Some(offer))) = state::command(hub, id, &Command::Offer) {
        return of_claude(&offer, thread);
    }
    if let Some(SessionReply::Settings(Some(caps))) = state::command(hub, id, &Command::Settings) {
        return of_acp(&caps);
    }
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
    let chosen = current.and_then(|current| {
        (offer.models.iter())
            .find(|model| model.value == current)
            .or_else(|| (offer.models.iter()).find(|model| !model.value.is_empty() && current.contains(&model.value)))
    });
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
        let chosen =
            (choices.iter().find(|choice| choice.value == *current)).map(|choice| of(&choice.value, &choice.name));
        (chosen, all)
    };
    let (model, models) = list(caps.model());
    let (effort, efforts) = list(caps.thought_level());
    Offered {
        model,
        effort,
        models,
        efforts,
        acp: true,
    }
}

/// Has session `id` run with `model` and `effort`, ids the iPhone read from [`offered`]; `None` keeps what it runs
/// with, one no longer offered is refused.
pub(crate) fn configure(hub: &Hub, id: u64, model: Option<&str>, effort: Option<&str>) -> Handled {
    let Some(state::Agent { thread, .. }) = state::agent(hub, id) else {
        return refused(t("Die Sitzung gibt es auf dem Server nicht mehr."));
    };
    let offered = offered(hub, id, &thread);
    let fits =
        |wanted: Option<&str>, among: &[Setting]| wanted.is_none_or(|wanted| among.iter().any(|s| s.id == wanted));
    if !fits(model, &offered.models) || !fits(effort, &offered.efforts) {
        return refused(t("Der Agent bietet diese Wahl nicht mehr an."));
    }
    for (wanted, is_effort) in [(model, false), (effort, true)] {
        let Some(wanted) = wanted else { continue };
        let took = if offered.acp {
            let Some((option, value)) = wanted.split_once(JOIN) else {
                return refused(t("Der Agent bietet diese Wahl nicht mehr an."));
            };
            let command = Command::SetOption {
                option: option.to_owned(),
                value: value.to_owned(),
            };
            matches!(state::command(hub, id, &command), Some(SessionReply::Applied(Ok(()))))
        } else if is_effort {
            state::handle(hub, id, &HandleCall::SetEffort(wanted.to_owned())).is_some()
        } else {
            let command = Command::SetModel(wanted.to_owned());
            matches!(state::command(hub, id, &command), Some(SessionReply::Applied(Ok(()))))
        };
        if !took {
            return refused(t("Der Agent hat den Befehl nicht angenommen."));
        }
    }
    Handled::Done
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
    }
}
