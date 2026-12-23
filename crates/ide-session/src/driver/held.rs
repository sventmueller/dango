//! What the user chooses while no agent takes it: kept from the agent that ended until the next one has it.

use ide_agent_core::AgentError;
use ide_thread::{Capabilities, Category, OptionValue, Update};

use crate::backend::Backend;
use crate::launch::Launch;

/// What a choice that was kept shows in the thread, or why it cannot be kept.
pub(super) type Kept = Result<Vec<Update>, AgentError>;

#[derive(Default)]
pub(super) struct Held {
    /// The settings of an agent that offers them, as the user last chose them.
    settings: Option<Capabilities>,
    model: Option<String>,
    effort: Option<String>,
}

impl Held {
    /// Keeps the settings the agent ended with, which the next one starts from.
    pub(super) fn keep(&mut self, settings: Option<Capabilities>) {
        self.settings = settings;
    }

    pub(super) fn settings(&self) -> Option<&Capabilities> {
        self.settings.as_ref()
    }

    /// Hands `launch` the model and effort chosen since the agent ended.
    pub(super) fn go_with(&mut self, launch: &mut Launch) {
        if let Some(model) = self.model.take() {
            launch.model = Some(model);
        }
        if let Some(effort) = self.effort.take() {
            launch.effort = Some(effort);
        }
    }

    /// Hands the agent that started again the settings its start did not take.
    pub(super) fn hand_over(&mut self, backend: &Backend) {
        let (Some(wanted), Some(caps)) = (self.settings.take(), backend.settings()) else {
            return;
        };
        let mut refused = Vec::new();
        for (option, value) in differing(&wanted, &caps) {
            refused.push(match value {
                OptionValue::Select { current, .. } => backend.set_option(&option, &current),
                OptionValue::Bool(on) => backend.set_flag(&option, on),
                OptionValue::Unknown(_) => continue,
            });
        }
        if let Some(mode) = wanted.mode.filter(|mode| caps.mode.as_ref() != Some(mode))
            && caps.modes.iter().any(|offered| offered.id == mode)
        {
            refused.push(backend.set_mode(&mode));
        }
        for error in refused.into_iter().filter_map(Result::err) {
            ide_core::diag::report("an agent that started again did not take a setting", error);
        }
    }

    /// Keeps the mode `mode`; `None` where the agent had no settings.
    pub(super) fn mode(&mut self, mode: &str) -> Option<Kept> {
        let caps = self.settings.as_mut()?;
        if !caps.modes.iter().any(|offered| offered.id == mode) {
            return Some(Err(AgentError::unsupported("mode of this name")));
        }
        caps.mode = Some(mode.to_owned());
        Some(Ok(vec![Update::Mode(mode.to_owned())]))
    }

    /// Keeps the setting `option` at `value`, as [`Held::mode`] keeps the mode.
    pub(super) fn option(&mut self, option: &str, value: &str) -> Option<Kept> {
        let caps = self.settings.as_mut()?;
        if option == "mode" && !caps.options.iter().any(|known| known.id == option) {
            return self.mode(value);
        }
        let Some(known) = caps.options.iter_mut().find(|known| known.id == option) else {
            return Some(Err(AgentError::unsupported("setting of this name")));
        };
        match &mut known.value {
            OptionValue::Select { current, choices } if choices.iter().any(|choice| choice.value == value) => {
                value.clone_into(current);
            }
            OptionValue::Select { .. } => return Some(Err(AgentError::unsupported("choice of this name"))),
            OptionValue::Bool(on) => *on = value == "true",
            OptionValue::Unknown(_) => return Some(Err(AgentError::unsupported("setting of this name"))),
        }
        Some(Ok(match known.category {
            Category::Model => vec![Update::Model(value.to_owned())],
            Category::ThoughtLevel => vec![Update::Effort((!value.is_empty()).then(|| value.to_owned()))],
            _ => Vec::new(),
        }))
    }

    /// Keeps `model` among the settings; `None` where the agent had none with a model.
    pub(super) fn model_option(&mut self, model: &str) -> Option<Kept> {
        let option = self.settings()?.model()?.id.clone();
        self.option(&option, model)
    }

    /// Keeps `model` for the next start.
    pub(super) fn model(&mut self, model: &str) -> Kept {
        self.model = Some(model.to_owned());
        Ok(vec![Update::Model(model.to_owned())])
    }

    /// Keeps the reasoning effort `effort` for the next start.
    pub(super) fn effort(&mut self, effort: &str) -> Kept {
        self.effort = Some(effort.to_owned());
        Ok(vec![Update::Effort(Some(effort.to_owned()))])
    }
}

/// The options `wanted` stands at that `now` offers and does not stand at, the model first since the others may
/// depend on it.
fn differing(wanted: &Capabilities, now: &Capabilities) -> Vec<(String, OptionValue)> {
    let mut found: Vec<(bool, String, OptionValue)> = (wanted.options.iter())
        .filter_map(|option| {
            let offered = now.options.iter().find(|offered| offered.id == option.id)?;
            let differs = match (&option.value, &offered.value) {
                (OptionValue::Select { current, .. }, OptionValue::Select { current: is, choices }) => {
                    current != is && choices.iter().any(|choice| choice.value == *current)
                }
                (OptionValue::Bool(on), OptionValue::Bool(is)) => on != is,
                _ => false,
            };
            differs.then(|| {
                (
                    option.category != Category::Model,
                    option.id.clone(),
                    option.value.clone(),
                )
            })
        })
        .collect();
    found.sort_by_key(|(later, ..)| *later);
    found.into_iter().map(|(_, id, value)| (id, value)).collect()
}

#[cfg(test)]
pub(super) mod tests {
    use ide_thread::{ConfigOption, Mode, OptionChoice};

    use super::*;
    use crate::{AgentPath, UserChoices};

    pub(in crate::driver) fn select(id: &str, category: Category, current: &str, choices: &[&str]) -> ConfigOption {
        ConfigOption {
            id: id.into(),
            name: id.into(),
            description: None,
            category,
            value: OptionValue::Select {
                current: current.into(),
                choices: (choices.iter())
                    .map(|value| OptionChoice {
                        value: (*value).into(),
                        name: (*value).into(),
                        description: None,
                        group: None,
                    })
                    .collect(),
            },
        }
    }

    #[test]
    fn an_agent_that_starts_again_gets_the_settings_it_offers_and_does_not_stand_at_the_model_first() {
        let wanted = Capabilities {
            options: vec![
                select("effort", Category::ThoughtLevel, "high", &["low", "high"]),
                select("model", Category::Model, "big", &["small", "big"]),
                select("gone", Category::Other("x".into()), "a", &["a"]),
                select("same", Category::Other("x".into()), "a", &["a", "b"]),
            ],
            ..Capabilities::default()
        };
        let now = Capabilities {
            options: vec![
                select("effort", Category::ThoughtLevel, "low", &["low", "high"]),
                select("model", Category::Model, "small", &["small", "big"]),
                select("same", Category::Other("x".into()), "a", &["a", "b"]),
            ],
            ..Capabilities::default()
        };
        let changes: Vec<String> = differing(&wanted, &now).into_iter().map(|(id, _)| id).collect();
        assert_eq!(changes, ["model", "effort"]);
    }

    fn held() -> Held {
        let mode = |id: &str| Mode {
            id: id.into(),
            name: id.into(),
            description: None,
        };
        let mut held = Held::default();
        held.keep(Some(Capabilities {
            modes: vec![mode("ask"), mode("code")],
            mode: Some("ask".into()),
            options: vec![select("m", Category::Model, "small", &["small", "big"])],
            ..Capabilities::default()
        }));
        held
    }

    #[test]
    fn a_choice_the_ended_agent_offered_is_kept_and_another_refused() {
        let mut held = held();
        assert_eq!(held.mode("code"), Some(Ok(vec![Update::Mode("code".into())])));
        assert!(matches!(held.mode("other"), Some(Err(_))));
        assert_eq!(held.option("mode", "ask"), Some(Ok(vec![Update::Mode("ask".into())])));
        assert_eq!(held.model_option("big"), Some(Ok(vec![Update::Model("big".into())])));
        assert!(matches!(held.model_option("huge"), Some(Err(_))));
        assert!(matches!(held.option("gone", "x"), Some(Err(_))));
        let kept = held.settings().unwrap();
        assert_eq!(kept.mode.as_deref(), Some("ask"));
        assert_eq!(kept.model().map(ConfigOption::current_value), Some("big".into()));
    }

    #[test]
    fn without_settings_the_model_and_effort_wait_for_the_next_start_once() {
        let mut held = Held::default();
        assert!(held.mode("code").is_none() && held.model_option("big").is_none());
        assert_eq!(held.model("big"), Ok(vec![Update::Model("big".into())]));
        assert_eq!(held.effort("high"), Ok(vec![Update::Effort(Some("high".into()))]));
        let mut launch = Launch::new(
            AgentPath::Scripted(crate::Script::new(Vec::new())),
            "/work",
            Vec::new(),
            UserChoices::default(),
        );
        held.go_with(&mut launch);
        assert_eq!(
            (launch.model.as_deref(), launch.effort.as_deref()),
            (Some("big"), Some("high"))
        );
        launch.model = None;
        held.go_with(&mut launch);
        assert_eq!(launch.model, None);
    }
}
