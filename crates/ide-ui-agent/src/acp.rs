//! Agent tabs with Codex, OpenCode and agents over ACP (E21): how each agent looks, starting it, and the composer's
//! menus filled from what the agent offers instead of Claude's fixed lists. Which agents there are, whether their
//! programs are on the login shell's PATH outside the workspace (E23) and how they start, `ide_session::agents` and
//! `ide_session::prepare` find: Codex and OpenCode speak their own protocols where the installed release does, else
//! their ACP adapter. An agent missing from the PATH runs from the version the app installed on the user's word
//! (`acp_install`).

use crate::tab_ref::TabRef;
pub use ide_session::agents::{AcpAgent, Agent, SandboxEffect, agent_name, set_offer};
use ide_session::{LaunchError, PathKind};
use ide_thread::{OptionValue, Thread};
use objc2::rc::Retained;
use objc2_app_kit::NSColor;
use splat_i18n::{t, tf};

use super::acp_install::Availability;
use super::model::settings::Setting;
use super::source::{Problem, Source};
use super::tab::AgentTab;
use ide_ui_common::util::{main_soon, ns};
mod start;

#[cfg(feature = "selftest")]
mod selftest_probe;

/// How an agent looks in the tab bar.
pub trait AgentLook {
    /// Its colour, which tells its tabs apart in the tab bar, with enough contrast in every appearance; the system's
    /// accent colour for an agent without one.
    fn colour(&self) -> Retained<NSColor>;

    /// The colours of its mark's left, top, right and bottom point in the tab bar, for an agent that shows four.
    fn four_colours(&self) -> Option<[Retained<NSColor>; 4]>;
}

impl AgentLook for Agent {
    fn colour(&self) -> Retained<NSColor> {
        match (self, rgb(self)) {
            (Agent::Claude, _) => super::style::terracotta(),
            (_, Some(rgb)) => super::style::accent(rgb),
            (_, None) => NSColor::controlAccentColor(),
        }
    }

    fn four_colours(&self) -> Option<[Retained<NSColor>; 4]> {
        four_colours_of(self.id())
    }
}

fn rgb(agent: &Agent) -> Option<super::style::Rgb> {
    brand(agent.id()).or_else(|| match agent {
        Agent::Acp(agent) => agent.colour().and_then(rgb_of),
        _ => None,
    })
}

/// The colour the owner gave an agent the app ships with, by the agent's or its CLI's id.
fn brand(id: &str) -> Option<super::style::Rgb> {
    use super::style::Rgb;
    match id {
        "claude" | "claude-acp" => Some(super::style::TERRACOTTA),
        "codex-acp" | "codex" => Some(Rgb(0x1F, 0x6F, 0xEB)),
        "opencode" => Some(Rgb(0x3A, 0x3A, 0x3C)),
        "gemini" | "antigravity-acp" | "agy" => Some(GOOGLE[0]),
        #[cfg(feature = "own-agent")]
        own if own == ide_agent::session::AGENT_ID => Some(Rgb(0x2D, 0xA4, 0x4E)),
        _ => None,
    }
}

/// Google's blue, yellow, red and green, which its agents' marks show as Gemini's star does: blue at the right, yellow
/// at the left, red at the top, green at the bottom.
const GOOGLE: [super::style::Rgb; 4] = [
    super::style::Rgb(0x42, 0x85, 0xF4),
    super::style::Rgb(0xFB, 0xBC, 0x04),
    super::style::Rgb(0xEA, 0x43, 0x35),
    super::style::Rgb(0x34, 0xA8, 0x53),
];

fn four_colours_of(id: &str) -> Option<[Retained<NSColor>; 4]> {
    let [blue, yellow, red, green] = GOOGLE.map(super::style::accent);
    matches!(id, "gemini" | "antigravity-acp" | "agy").then(|| [yellow, red, blue, green])
}

fn rgb_of(hex: &str) -> Option<super::style::Rgb> {
    let hex = hex.strip_prefix('#')?;
    let value = u32::from_str_radix(hex, 16).ok().filter(|_| hex.len() == 6)?;
    let part = |shift: u32| u8::try_from((value >> shift) & 0xff).unwrap_or(0);
    Some(super::style::Rgb(part(16), part(8), part(0)))
}

/// The model and mode pills, the sandbox switch and its explanation, from what the agent offers.
pub(crate) fn refresh_acp_pills(tab: &AgentTab, agent: &AcpAgent) {
    let state = tab.state.borrow();
    let caps = state.acp_caps().cloned().unwrap_or_default();
    let model = caps
        .model()
        .map_or_else(|| t("Modell des Agenten").to_string(), |m| m.current_name());
    let pill = match caps.thought_level() {
        Some(level) => tf("{} · {}", &[&model, &ide_session::words::current(level)]),
        None => model,
    };
    tab.composer.model.setTitle(&ns(&pill));
    tab.composer
        .model
        .setEnabled(caps.model().is_some() || caps.thought_level().is_some());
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
    tab.composer.mode.setTitle(&ns(&mode));
    tab.composer.mode.setEnabled(!caps.modes.is_empty());
    tab.composer
        .mode
        .setImage(ide_ui_common::util::symbol("slider.horizontal.3", &mode).as_deref());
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
    tab.composer.sandbox.setEnabled(available);
    tab.composer
        .sandbox
        .setImage(ide_ui_common::util::symbol(symbol, &tip).as_deref());
    tab.composer.sandbox.setContentTintColor(Some(&tint));
    tab.composer.sandbox.setToolTip(Some(&ns(&tip)));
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
            super::choices::remember(tab.agent.id(), |choice| {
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
    let (puts, hold) = puts(&caps, &super::choices::of(tab.agent.id()), &open);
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
            super::choices::remember(tab.agent.id(), |choice| choice.mode = Some(mode));
        }
    });
}

/// What a session on the path `kind` that did not start shows: an agent that refuses an untrusted workspace offers to
/// trust it, every other error says what went wrong in the words of the path's own error.
pub(crate) fn launch_problem(error: LaunchError, kind: PathKind) -> Problem {
    match error {
        LaunchError::Untrusted(why) => Problem::Untrusted(why),
        other => Problem::Start(ide_session::prepare::start_problem(kind, other)),
    }
}

/// What an agent whose program ended on its own shows, from the end of its stderr: an exit once its session had
/// `opened`, else a start that failed.
fn ended_problem(opened: bool, stderr: &str) -> Problem {
    let last = stderr
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_string);
    if opened {
        return Problem::Exited(last);
    }
    Problem::Start(last.map_or_else(
        || t("Das Programm hat sich ohne Meldung beendet.").to_string(),
        |why| tf("Das Programm hat sich beim Start beendet: {}", &[&why]),
    ))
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
mod colour_tests {
    use super::*;

    #[test]
    fn every_shipped_agent_has_the_colour_the_owner_gave_it() {
        assert_eq!(brand("claude"), Some(super::super::style::TERRACOTTA));
        assert_eq!(brand("codex-acp"), brand("codex"), "the agent and its CLI look alike");
        assert!(brand("opencode").is_some());
        assert_eq!(brand("someone-else"), None);
    }

    #[test]
    fn only_googles_agents_show_four_colours() {
        assert!(four_colours_of("antigravity-acp").is_some());
        assert!(four_colours_of("agy").is_some());
        assert!(four_colours_of("codex-acp").is_none());
    }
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
    fn colours_of_the_register_are_read_as_six_hex_digits() {
        assert_eq!(rgb_of("#1F6FEB"), Some(crate::style::Rgb(0x1F, 0x6F, 0xEB)));
        assert_eq!(rgb_of("1F6FEB"), None);
        assert_eq!(rgb_of("#FFF"), None);
        assert_eq!(rgb_of("#GGGGGG"), None);
    }

    #[test]
    fn an_agent_that_ends_on_its_own_says_so_with_its_last_words() {
        assert_eq!(
            ended_problem(true, "loading\nthe model crashed\n\n"),
            Problem::Exited(Some("the model crashed".into()))
        );
        assert_eq!(ended_problem(true, "  \n"), Problem::Exited(None));
        assert_eq!(
            ended_problem(false, "error: no API key\n"),
            Problem::Start("Das Programm hat sich beim Start beendet: error: no API key".into())
        );
        assert_eq!(
            ended_problem(false, ""),
            Problem::Start("Das Programm hat sich ohne Meldung beendet.".into())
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
