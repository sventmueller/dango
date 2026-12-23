//! Agent tabs with Codex, OpenCode and agents over ACP (E21): how each agent looks, starting it, and the composer's
//! menus filled from what the agent offers instead of Claude's fixed lists. Which agents there are, whether their
//! programs are on the login shell's PATH outside the workspace (E23) and how they start, `ide_session::agents` and
//! `ide_session::prepare` find: Codex and OpenCode speak their own protocols where the installed release does, else
//! their ACP adapter. An agent missing from the PATH runs from the version the app installed on the user's word
//! (`acp_install`).

use crate::tab_ref::TabRef;
pub(crate) use ide_session::agents::{AcpAgent, Agent, SandboxEffect};
use ide_thread::OptionValue;
use objc2_app_kit::NSColor;
use splat_i18n::{t, tf};

use super::composer::{ModePill, ModelPill, Pills, SandboxPill};
use super::model::State;
use super::model::settings::Setting;
use super::tab::AgentTab;

#[cfg(feature = "selftest")]
mod selftest_probe;

/// The composer's pills of the tab in `state`, from what `agent` offers.
pub(crate) fn pills(state: &State, agent: &AcpAgent) -> Pills {
    let caps = state.acp_caps().cloned().unwrap_or_default();
    let model = caps
        .model()
        .map_or_else(|| t("Modell des Agenten").to_string(), |m| m.current_name());
    let pill = match caps.thought_level() {
        Some(level) => tf("{} · {}", &[&model, &ide_session::words::current(level)]),
        None => model,
    };
    let mode = caps
        .mode
        .as_ref()
        .and_then(|id| caps.modes.iter().find(|m| m.id == *id))
        .map_or_else(
            || t("Standard").to_string(),
            |m| {
                ide_session::words::mode(agent.id(), &m.id).map_or_else(|| m.name.clone(), |(name, _)| name.to_string())
            },
        );
    let available = agent.sandbox_available();
    let (symbol, tint, tip) = match (available, state.sandbox()) {
        (false, _) => (
            "shield.slash",
            NSColor::tertiaryLabelColor(),
            sandbox_unavailable(agent.name()),
        ),
        (true, true) => (
            "checkmark.shield.fill",
            NSColor::systemGreenColor(),
            tf("Sandbox an: {}", &[&effect_text(agent.effect())]),
        ),
        (true, false) => (
            "shield.slash",
            NSColor::secondaryLabelColor(),
            tf("Sandbox aus; eingeschaltet gilt: {}", &[&effect_text(agent.effect())]),
        ),
    };
    Pills {
        model: ModelPill {
            title: pill,
            enabled: caps.model().is_some() || caps.thought_level().is_some(),
        },
        mode: ModePill {
            title: mode,
            symbol: "slider.horizontal.3",
            symbol_leads: false,
            enabled: !caps.modes.is_empty(),
            tip: None,
        },
        sandbox: SandboxPill {
            symbol,
            tint,
            says: tip.clone(),
            enabled: available,
            tip,
        },
    }
}

/// Sets the agent's option `option`, its model or how much it thinks, to `value`, which wins over the pick of the
/// agent's last session still to be put on this one (E432); the agent's next sessions start with it once this one
/// took it (E431).
pub(crate) fn acp_set_option(tab: &AgentTab, option: &str, value: &str) {
    let caps = tab.state.borrow().acp_caps().cloned().unwrap_or_default();
    let effort = caps.thought_level().is_some_and(|o| o.id == option);
    tab.state
        .borrow_mut()
        .pick_applied(if effort { Setting::Effort } else { Setting::Model }, true);
    let Some(driven) = tab.state.borrow().source().tab_session().cloned() else {
        return ide_core::diag::report("choosing a model", crate::driven::gone());
    };
    let (back, value) = (TabRef::of(tab), value.to_string());
    driven.set_option_then(option, &value.clone(), move |result| {
        if let Err(error) = result {
            return ide_core::diag::report("choosing a model", &error);
        }
        if let Some(tab) = back.get() {
            super::choices::remember(tab.identity.agent().id(), |choice| {
                let slot = if effort { &mut choice.effort } else { &mut choice.model };
                *slot = Some(value);
            });
        }
    });
}

/// What putting the user's last picks on a session asks of it.
#[derive(Debug, PartialEq, Eq)]
enum Put {
    Option { id: String, value: String },
    Mode(String),
}

/// What putting `choice` on a session that offers `caps` asks of it for the settings `open`, and the settings that
/// hold already or have no pick; a setting the agent does not offer yet, or not with the picked value, stays open.
fn puts(
    caps: &ide_thread::Capabilities,
    choice: &crate::AgentChoice,
    open: &[Setting],
) -> (Vec<(Setting, Put)>, Vec<Setting>) {
    let (mut puts, mut hold) = (Vec::new(), Vec::new());
    for &setting in open {
        let (option, wanted) = match setting {
            Setting::Model => (caps.model(), &choice.model),
            Setting::Effort => (caps.thought_level(), &choice.effort),
            Setting::Mode => {
                match &choice.mode {
                    None => hold.push(setting),
                    Some(mode) if caps.mode.as_ref() == Some(mode) => hold.push(setting),
                    Some(mode) if caps.modes.iter().any(|m| &m.id == mode) => {
                        puts.push((setting, Put::Mode(mode.clone())));
                    }
                    Some(_) => {}
                }
                continue;
            }
        };
        let Some(wanted) = wanted else {
            hold.push(setting);
            continue;
        };
        let Some(option) = option else { continue };
        let OptionValue::Select { current, choices } = &option.value else {
            hold.push(setting);
            continue;
        };
        if current == wanted {
            hold.push(setting);
        } else if choices.iter().any(|c| &c.value == wanted) {
            let id = option.id.clone();
            puts.push((
                setting,
                Put::Option {
                    id,
                    value: wanted.clone(),
                },
            ));
        }
    }
    (puts, hold)
}

/// Puts a session on the model, thought level and mode the user picked last for the agent, each as soon as the agent
/// offers it; a pick the agent did not take is tried again the next time it tells what it offers or rests (E432).
pub(crate) fn acp_apply_choice(tab: &AgentTab) {
    let Some((caps, open)) = tab.state.borrow().apply_picks() else {
        return;
    };
    let (puts, hold) = puts(&caps, &super::choices::of(tab.identity.agent().id()), &open);
    for setting in hold {
        tab.state.borrow_mut().pick_applied(setting, true);
    }
    let Some(driven) = tab.state.borrow().source().tab_session().cloned() else {
        return;
    };
    for (setting, put) in puts {
        let back = TabRef::of(tab);
        let done = move |result: Result<(), ide_core::explain::Explained>| {
            if let Err(error) = &result {
                ide_core::diag::report("choosing what was picked last", error);
            }
            if let Some(tab) = back.get() {
                tab.state.borrow_mut().pick_applied(setting, result.is_ok());
            }
        };
        match put {
            Put::Option { id, value } => driven.set_option_then(&id, &value, done),
            Put::Mode(mode) => driven.set_mode_then(&mode, done),
        }
    }
}

/// Switches the agent to the mode `mode`, which wins over the mode of the agent's last session still to be put on
/// this one (E432); the agent's next sessions start with it once this one took it (E431).
pub(crate) fn acp_set_mode(tab: &AgentTab, mode: String) {
    tab.state.borrow_mut().pick_applied(Setting::Mode, true);
    let Some(driven) = tab.state.borrow().source().tab_session().cloned() else {
        return ide_core::diag::report("choosing a mode", crate::driven::gone());
    };
    let back = TabRef::of(tab);
    driven.set_mode_then(&mode.clone(), move |result| {
        if let Err(error) = result {
            return ide_core::diag::report("choosing a mode", &error);
        }
        if let Some(tab) = back.get() {
            super::choices::remember(tab.identity.agent().id(), |choice| choice.mode = Some(mode));
        }
    });
}

/// What switching the sandbox on limits for an agent with `effect`.
pub(crate) fn effect_text(effect: SandboxEffect) -> String {
    match effect {
        SandboxEffect::ShellCommands => {
            t("Shell-Befehle laufen abgeschirmt; Datei- und Webwerkzeuge nicht").to_string()
        }
        SandboxEffect::WorkspaceWrite => {
            t("Befehle und Änderungen schreiben nur im Projekt, ohne Netzwerk").to_string()
        }
        SandboxEffect::ProjectWritesOnly => {
            t("Schreiben nur im Projekt; Lesen überall und Netzwerk bleiben offen").to_string()
        }
        SandboxEffect::None => t("Keine Sandbox").to_string(),
    }
}

fn sandbox_unavailable(name: &str) -> String {
    tf("{} bietet keine Sandbox, die sich hier einschalten lässt", &[name])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn select(id: &str, category: ide_thread::Category, current: &str, choices: &[&str]) -> ide_thread::ConfigOption {
        ide_thread::ConfigOption {
            id: id.into(),
            name: id.into(),
            description: None,
            category,
            value: OptionValue::Select {
                current: current.into(),
                choices: (choices.iter())
                    .map(|value| ide_thread::OptionChoice {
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
    fn each_last_pick_goes_onto_the_session_once_its_agent_offers_it() {
        let choice = crate::AgentChoice {
            model: Some("big".into()),
            effort: Some("high".into()),
            mode: Some("plan".into()),
            remote: None,
        };
        let all = Setting::ALL;
        let mut caps = ide_thread::Capabilities::default();
        assert_eq!(
            puts(&caps, &choice, &all),
            (Vec::new(), Vec::new()),
            "nothing offered, all stay open"
        );
        caps.options = vec![select("m", ide_thread::Category::Model, "small", &["small", "big"])];
        assert_eq!(
            puts(&caps, &choice, &all),
            (
                vec![(
                    Setting::Model,
                    Put::Option {
                        id: "m".into(),
                        value: "big".into()
                    }
                )],
                Vec::new()
            ),
            "the model offered first goes on alone"
        );
        caps.options.push(select(
            "t",
            ide_thread::Category::ThoughtLevel,
            "high",
            &["low", "high"],
        ));
        caps.modes = vec![ide_thread::Mode {
            id: "plan".into(),
            name: "Plan".into(),
            description: None,
        }];
        assert_eq!(
            puts(&caps, &choice, &[Setting::Effort, Setting::Mode]),
            (vec![(Setting::Mode, Put::Mode("plan".into()))], vec![Setting::Effort]),
            "an effort in effect holds, a mode offered later goes on"
        );
        let none = crate::AgentChoice::default();
        assert_eq!(
            puts(&caps, &none, &all),
            (Vec::new(), all.to_vec()),
            "without picks all hold"
        );
    }

    #[test]
    fn the_sandbox_switch_says_what_it_limits_and_is_off_limits_without_one() {
        let switch = |id: &str, on: bool| {
            let agent = AcpAgent::find(id).expect("a preset");
            let thread = ide_thread::Thread::new(ide_thread::ThreadId::new(), id, std::path::Path::new("/p"));
            let mut state = State::new(
                &Agent::Acp(agent.clone()),
                crate::source::Source::Idle,
                std::sync::Arc::new(thread),
                crate::AgentChoice::default(),
            );
            if on {
                state.toggle_sandbox();
            }
            let sandbox = pills(&state, &agent).sandbox;
            (sandbox.says, sandbox.enabled)
        };
        let limits = "Schreiben nur im Projekt; Lesen überall und Netzwerk bleiben offen";
        assert_eq!(
            switch("gemini", false),
            (format!("Sandbox aus; eingeschaltet gilt: {limits}"), true)
        );
        assert_eq!(switch("gemini", true), (format!("Sandbox an: {limits}"), true));
        assert_eq!(
            switch("opencode", false),
            (
                "OpenCode bietet keine Sandbox, die sich hier einschalten lässt".into(),
                false
            )
        );
    }

    #[test]
    fn the_sandbox_says_what_it_limits() {
        let effects = [
            SandboxEffect::ShellCommands,
            SandboxEffect::WorkspaceWrite,
            SandboxEffect::ProjectWritesOnly,
            SandboxEffect::None,
        ]
        .map(effect_text);
        assert_eq!(effects[3], "Keine Sandbox");
        assert_eq!(
            effects.iter().collect::<std::collections::BTreeSet<_>>().len(),
            4,
            "each effect has words of its own"
        );
        assert_eq!(
            sandbox_unavailable("OpenCode"),
            "OpenCode bietet keine Sandbox, die sich hier einschalten lässt"
        );
    }
}
