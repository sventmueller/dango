//! The model and effort a new session of an agent that offers them only after its start is put on, once it offers
//! them (E420): the choice waits beside the session and is applied on the first flush that brings the options. A
//! released ACP session that starts again gets the model, effort and mode it last ran with the same way (E433).

use std::sync::mpsc::Sender;

use ide_session::SessionId;
use ide_thread::{Capabilities, ConfigOption, OptionValue};

use super::Book;

/// The model and effort still to apply to a session, and who waits for the agent's first offer.
pub(super) struct Wanted {
    model: Option<String>,
    effort: Option<String>,
    mode: Option<String>,
    offered: Option<Sender<()>>,
}

impl Wanted {
    pub(super) fn new(model: Option<String>, effort: Option<String>, offered: Sender<()>) -> Wanted {
        Wanted {
            model,
            effort,
            mode: None,
            offered: Some(offered),
        }
    }

    /// What a released session ran with, wanted again as it starts, with nobody waiting for the offer.
    pub(super) fn again(model: Option<String>, effort: Option<String>, mode: Option<String>) -> Wanted {
        Wanted {
            model,
            effort,
            mode,
            offered: None,
        }
    }

    fn is_done(&self) -> bool {
        self.model.is_none() && self.effort.is_none() && self.mode.is_none()
    }
}

/// The option changes `caps` call for to meet `wanted`, as option id and value; what the agent offers counts as
/// settled, whether it already had the value or does not list it, and what it does not offer yet stays wanted.
fn changes(caps: &Capabilities, wanted: &mut Wanted) -> Vec<(String, String)> {
    let mut changes = Vec::new();
    for (option, value) in [
        (caps.model(), &mut wanted.model),
        (caps.thought_level(), &mut wanted.effort),
    ] {
        let Some(option) = option else {
            continue;
        };
        if let Some(value) = value.take()
            && let Some(change) = change(option, value)
        {
            changes.push(change);
        }
    }
    changes
}

/// The mode `caps` call for to meet `wanted`, once the agent reports its modes; one it does not offer is left.
fn mode_change(caps: &Capabilities, wanted: &mut Wanted) -> Option<String> {
    if caps.modes.is_empty() {
        return None;
    }
    let mode = wanted.mode.take()?;
    let offered = caps.modes.iter().any(|offered| offered.id == mode);
    (offered && caps.mode.as_deref() != Some(mode.as_str())).then_some(mode)
}

fn change(option: &ConfigOption, value: String) -> Option<(String, String)> {
    let OptionValue::Select { current, choices } = &option.value else {
        return None;
    };
    (*current != value && choices.iter().any(|offered| offered.value == value)).then(|| (option.id.clone(), value))
}

/// Applies what session `session` still wants once its agent offers settings, telling the waiter at the first offer.
pub(super) fn settle(book: &mut Book, session: SessionId) {
    let Some(record) = book.sessions.get_mut(session) else {
        return;
    };
    let Some(wanted) = &mut record.wanted else {
        return;
    };
    let Some(driver) = book.registry.get_mut(session) else {
        return;
    };
    let Some(caps) = driver.settings() else {
        return;
    };
    for (option, value) in changes(&caps, wanted) {
        if let Err(error) = driver.set_option(&option, &value) {
            ide_core::diag::report("a new session did not take the model or effort picked last", error);
        }
    }
    if let Some(mode) = mode_change(&caps, wanted)
        && let Err(error) = driver.set_mode(&mode)
    {
        ide_core::diag::report("a session that started again did not take its mode", error);
    }
    if let Some(offered) = wanted.offered.take() {
        let _ = offered.send(());
    }
    if wanted.is_done() {
        record.wanted = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_thread::{Category, OptionChoice};

    fn option(id: &str, category: Category, current: &str, choices: &[&str]) -> ConfigOption {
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
    fn the_saved_choice_waits_for_the_options_and_is_applied_where_they_offer_it() {
        let (offered, _heard) = std::sync::mpsc::channel();
        let mut wanted = Wanted::new(Some("big".into()), Some("high".into()), offered);
        assert!(changes(&Capabilities::default(), &mut wanted).is_empty());
        assert!(!wanted.is_done(), "nothing offered yet, so the choice waits");

        let models = Capabilities {
            options: vec![option("model", Category::Model, "small", &["small", "big"])],
            ..Capabilities::default()
        };
        assert_eq!(changes(&models, &mut wanted), [("model".to_owned(), "big".to_owned())]);
        assert!(!wanted.is_done(), "the effort comes later");

        let both = Capabilities {
            options: vec![
                option("model", Category::Model, "big", &["small", "big"]),
                option("effort", Category::ThoughtLevel, "low", &["low", "medium"]),
            ],
            ..Capabilities::default()
        };
        assert!(changes(&both, &mut wanted).is_empty(), "an effort not offered is left");
        assert!(wanted.is_done());
    }

    #[test]
    fn a_session_started_again_takes_its_mode_once_the_agent_reports_its_modes() {
        let mode = |id: &str| ide_thread::Mode {
            id: id.into(),
            name: id.into(),
            description: None,
        };
        let mut wanted = Wanted::again(None, None, Some("plan".into()));
        assert_eq!(mode_change(&Capabilities::default(), &mut wanted), None);
        assert!(!wanted.is_done(), "no modes reported yet");
        let caps = Capabilities {
            modes: vec![mode("ask"), mode("plan")],
            mode: Some("ask".into()),
            ..Capabilities::default()
        };
        assert_eq!(mode_change(&caps, &mut wanted), Some("plan".into()));
        assert!(wanted.is_done());
        let mut gone = Wanted::again(None, None, Some("vanished".into()));
        assert_eq!(mode_change(&caps, &mut gone), None, "a mode not offered is left");
        assert!(gone.is_done());
    }
}
