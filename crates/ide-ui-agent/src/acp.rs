//! Agent tabs with Codex, OpenCode and agents over ACP (E21): how each agent looks, starting it, and the composer's
//! menus filled from what the agent offers instead of Claude's fixed lists. Which agents there are, whether their
//! programs are on the login shell's PATH outside the workspace (E16) and how they start, `ide_session::agents` and
//! `ide_session::prepare` find: Codex and OpenCode speak their own protocols where the installed release does, else
//! their ACP adapter. An agent missing from the PATH runs from the version the app installed on the user's word
//! (`acp_install`).

pub use ide_session::agents::{AcpAgent, Agent, SandboxEffect, agent_name, set_offer};
use ide_session::{LaunchError, PathKind};
use ide_thread::{OptionValue, Thread};
use ide_ui_common::workspace_host::Trust;
use objc2::rc::Retained;
use objc2_app_kit::NSColor;
use splat_i18n::{t, tf};

use super::acp_install::Availability;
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

/// The agent's own colour, if it has one.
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

/// Sets the agent's option `option`, its model or how much it thinks, to `value`, and remembers it for the
/// agent's next sessions.
pub(crate) fn acp_set_option(tab: &AgentTab, option: &str, value: &str) {
    let result = tab.state.borrow().source().set_option(option, value);
    if let Err(error) = result {
        return ide_core::diag::report("choosing a model", &error);
    }
    let caps = tab.state.borrow().acp_caps().cloned().unwrap_or_default();
    let effort = caps.thought_level().is_some_and(|o| o.id == option);
    super::choices::remember(tab.agent.id(), |choice| {
        let slot = if effort { &mut choice.effort } else { &mut choice.model };
        *slot = Some(value.to_string());
    });
}

/// Puts a session that just told its options on the model, thought level and mode the user picked last for the
/// agent, those it offers; once per session.
pub(crate) fn acp_apply_choice(tab: &AgentTab) {
    let Some(caps) = tab.state.borrow_mut().apply_picks() else {
        return;
    };
    let choice = super::choices::of(tab.agent.id());
    for (option, wanted) in [(caps.model(), choice.model), (caps.thought_level(), choice.effort)] {
        let (Some(option), Some(wanted)) = (option, wanted) else {
            continue;
        };
        let OptionValue::Select { current, choices } = &option.value else {
            continue;
        };
        if *current != wanted && choices.iter().any(|c| c.value == wanted) {
            let result = tab.state.borrow().source().set_option(&option.id, &wanted);
            if let Err(error) = result {
                ide_core::diag::report("choosing the model picked last", &error);
            }
        }
    }
    if let Some(mode) = choice.mode
        && caps.mode.as_ref() != Some(&mode)
        && caps.modes.iter().any(|m| m.id == mode)
    {
        let result = tab.state.borrow().source().set_acp_mode(&mode);
        if let Err(error) = result {
            ide_core::diag::report("choosing the mode picked last", &error);
        }
    }
}

/// Switches the agent to the mode `mode` and remembers it for the agent's next sessions.
pub(crate) fn acp_set_mode(tab: &AgentTab, mode: String) {
    let result = tab.state.borrow().source().set_acp_mode(&mode);
    if let Err(error) = result {
        return ide_core::diag::report("choosing a mode", &error);
    }
    super::choices::remember(tab.agent.id(), |choice| choice.mode = Some(mode));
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
