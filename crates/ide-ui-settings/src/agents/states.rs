//! What the Agents tab says about each agent and about the ways over ACP that stand in for an agent's own protocol, and
//! what it offers for them.

use std::collections::HashMap;
use std::path::Path;
use std::time::SystemTime;

use ide_acp::register::{PRESETS, Preset};
use ide_session::agents::{CLAUDE_ACP, CODEX_PRESET, OPENCODE_PRESET};
use ide_session::prepare::OwnProtocol;
use objc2::sel;
use splat_i18n::{t, tf};

use super::found::{Found, Have};
use super::{Action, Mark};

/// A line's dot, its state in words and its buttons.
type Line = (Mark, String, Vec<Action>);

/// Whether `preset` installs an adapter beside the agent's own program instead of the agent itself.
pub(super) fn is_adapter(preset: &Preset) -> bool {
    [CODEX_PRESET, CLAUDE_ACP].contains(&preset.id)
}

/// Whether `preset` has a line among the agents; Claude has one of its own.
pub(super) fn is_agent(preset: &Preset) -> bool {
    preset.offered && preset.id != CLAUDE_ACP
}

/// The name of what `preset` installs.
pub(super) fn title(preset: &Preset) -> String {
    match preset.id {
        CLAUDE_ACP => over_acp("Claude"),
        _ if is_adapter(preset) => over_acp(preset.name),
        _ => preset.name.to_string(),
    }
}

fn over_acp(agent: &str) -> String {
    tf("{} über ACP", &[agent])
}

/// The button that removes the agent at `place`, which `removal::agent_at` reads.
pub(super) fn removal(place: isize) -> Action {
    (t("Deinstallieren …").to_string(), sel!(ideAgentsRemove:), place)
}

/// What the tab says about the agent of `preset`, at `index` of the presets, of which this Mac has `have`, and what it
/// offers; `own` tells how an agent with a protocol of its own stands with it.
pub(super) fn preset_state(preset: &Preset, index: isize, have: &Have, own: Option<&OwnProtocol>) -> Line {
    if is_adapter(preset) {
        let (mark, state) = beside_adapter(preset, have, own);
        return (mark, state, Vec::new());
    }
    let (mark, state, actions) = installable(preset, index, have);
    match own {
        Some(own) if *own != OwnProtocol::Spoken && *have != Have::Missing => (mark, over_acp_state(own), actions),
        _ => (mark, state, actions),
    }
}

/// What the tab says about an agent whose own program the app does not install, while `adapter` is there of the
/// adapter that stands in for it.
fn beside_adapter(preset: &Preset, adapter: &Have, own: Option<&OwnProtocol>) -> (Mark, String) {
    let program = preset.cli.unwrap_or(preset.name);
    match own.unwrap_or(&OwnProtocol::Missing) {
        OwnProtocol::Spoken => (Mark::Ready, tf("Bereit · {} im PATH", &[program])),
        own if *adapter != Have::Missing => (Mark::Ready, over_acp_state(own)),
        OwnProtocol::Refused { needed } => (
            Mark::Partial,
            tf(
                "{} ist nicht nutzbar: Version {} oder neuer installieren",
                &[program, needed],
            ),
        ),
        OwnProtocol::Missing => (
            Mark::Absent,
            tf(
                "Nicht gefunden: {} im Terminal installieren und dort anmelden",
                &[program],
            ),
        ),
    }
}

/// That an agent runs over ACP, with the release that would speak its own protocol.
fn over_acp_state(own: &OwnProtocol) -> String {
    match own {
        OwnProtocol::Refused { needed } => tf("Bereit über ACP · direkt erst ab Version {}", &[needed]),
        OwnProtocol::Missing | OwnProtocol::Spoken => t("Bereit über ACP").to_string(),
    }
}

/// What the tab says about what `preset` installs, at `index` of the presets, and what it offers.
fn installable(preset: &Preset, index: isize, have: &Have) -> Line {
    match have {
        Have::OnPath => (Mark::Ready, tf("Bereit · {} im PATH", &[preset.on_path.0]), Vec::new()),
        Have::Installed { version, previous } => {
            let mut actions = Vec::new();
            let pinned = preset.pinned.version();
            if *version != pinned {
                actions.push((tf("Auf {} aktualisieren", &[pinned]), sel!(ideAgentsInstall:), index));
            }
            if let Some(previous) = previous {
                actions.push((tf("Zurück zu {}", &[previous]), sel!(ideAgentsRollback:), index));
            }
            actions.push(removal(index));
            (Mark::Ready, tf("Bereit · Version {}", &[version]), actions)
        }
        Have::Ready => (Mark::Ready, t("Bereit").to_string(), Vec::new()),
        Have::Missing => (
            Mark::Absent,
            t("Nicht vorhanden").to_string(),
            vec![(t("Installieren …").to_string(), sel!(ideAgentsInstall:), index)],
        ),
    }
}

/// The ways over ACP that stand in for an agent's own protocol, each with its name; `progress` tells what is being
/// installed or removed.
pub(super) fn fallback_states(found: &Found, progress: &HashMap<String, String>) -> Vec<(String, Line)> {
    let mut lines = Vec::new();
    for (n, preset) in PRESETS.iter().enumerate() {
        let index = isize::try_from(n).unwrap_or(-1);
        let have = found.presets.get(preset.id);
        let line = match (preset.id, progress.get(preset.id), have) {
            (OPENCODE_PRESET, ..) => (
                Mark::Blank,
                t("In OpenCode enthalten, nichts zu installieren").to_string(),
                Vec::new(),
            ),
            (CODEX_PRESET | CLAUDE_ACP, Some(progress), _) => (Mark::Busy, progress.clone(), Vec::new()),
            (CODEX_PRESET | CLAUDE_ACP, None, None) => {
                let (mark, state) = unknown_state(found.searched);
                (mark, state, Vec::new())
            }
            (CODEX_PRESET | CLAUDE_ACP, None, Some(have)) => {
                let (mark, state, actions) = installable(preset, index, have);
                let state = match have {
                    Have::Missing if preset.id == CLAUDE_ACP => {
                        t("Nicht installiert und nur nötig, wenn claude fehlt oder nicht startet").to_string()
                    }
                    Have::Missing => t("Nicht installiert und nur nötig, wenn codex fehlt oder zu alt ist").to_string(),
                    _ => state,
                };
                (mark, state, actions)
            }
            _ => continue,
        };
        lines.push((
            over_acp(if preset.id == CLAUDE_ACP { "Claude" } else { preset.name }),
            line,
        ));
    }
    lines
}

/// What the tab says about an agent the disk was not asked about yet: that the login shell's environment is still read,
/// or that the search runs.
pub(super) fn unknown_state(has_environment: bool) -> (Mark, String) {
    let words = if has_environment {
        t("Wird gesucht …")
    } else {
        t("Umgebung der Login-Shell wird gelesen …")
    };
    (Mark::Busy, words.to_string())
}

/// What the tab says about Claude, whose own program is at `program`; without it Claude runs over ACP where the
/// adapter is there (`adapter`).
pub(super) fn claude_state(program: Option<&Path>, adapter: bool) -> (Mark, String) {
    match program {
        Some(path) => (
            Mark::Ready,
            tf("Bereit · {}", &[&ide_ui_common::panel::display_path(path)]),
        ),
        None if adapter => (Mark::Ready, t("Bereit über ACP").to_string()),
        None => (
            Mark::Absent,
            t("Nicht gefunden: claude im Terminal installieren und dort anmelden").to_string(),
        ),
    }
}

/// What the tab says about the registry, which lists so many agents since then, or about the fetch that got to
/// `progress`, and what it offers.
pub(super) fn register_state(progress: Option<String>, register: Option<(usize, SystemTime)>) -> (String, Vec<Action>) {
    match (progress, register) {
        (Some(progress), _) => (progress, Vec::new()),
        (None, Some((entries, at))) => (
            tf("{} Agenten, Stand {}", &[&entries.to_string(), &ide_ui_agent::age(at)]),
            vec![
                (t("Anzeigen …").to_string(), sel!(ideAgentsShowRegister:), 0),
                (t("Neu laden").to_string(), sel!(ideAgentsFetch:), 0),
            ],
        ),
        (None, None) => (
            t("Noch nicht geladen").to_string(),
            vec![(t("Register laden").to_string(), sel!(ideAgentsFetch:), 0)],
        ),
    }
}
