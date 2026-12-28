use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::SystemTime;

use ide_acp::register::{self, Preset};
use ide_session::prepare::OwnProtocol;

use super::found::Have;
use super::*;

fn codex() -> &'static Preset {
    register::preset("codex-acp").unwrap()
}

fn installed(version: &str, previous: Option<&str>) -> Have {
    Have::Installed {
        version: version.into(),
        previous: previous.map(Into::into),
    }
}

fn titles(actions: &[Action]) -> Vec<&str> {
    actions.iter().map(|(title, ..)| title.as_str()).collect()
}

/// The line of Codex's adapter among the ways over ACP, of which this Mac has `have`.
fn adapter_line(have: Have) -> (Mark, String, Vec<Action>) {
    let found = Found {
        searched: true,
        presets: BTreeMap::from([("codex-acp", have)]),
        ..Found::default()
    };
    let mut lines = fallback_states(&found, &HashMap::new());
    assert_eq!(lines[0].0, "Codex über ACP");
    lines.remove(0).1
}

#[test]
fn an_installed_adapter_offers_its_newer_version_the_way_back_and_its_removal() {
    let pinned = codex().pinned.version();
    let (mark, state, actions) = adapter_line(installed("0.0.1", Some("0.0.0")));
    assert_eq!((mark, state.as_str()), (Mark::Ready, "Bereit · Version 0.0.1"));
    assert_eq!(
        titles(&actions),
        [
            &format!("Auf {pinned} aktualisieren"),
            "Zurück zu 0.0.0",
            "Deinstallieren …"
        ]
    );
    assert_eq!(titles(&adapter_line(installed(pinned, None)).2), ["Deinstallieren …"]);
    let (mark, _, actions) = adapter_line(Have::Missing);
    assert_eq!((mark, titles(&actions)), (Mark::Absent, vec!["Installieren …"]));
    assert!(
        adapter_line(Have::OnPath).2.is_empty(),
        "the app removes only what it installed"
    );
}

#[test]
fn codex_is_ready_with_its_own_program_whether_or_not_the_adapter_is_there() {
    let state = |have: &Have, own: &OwnProtocol| {
        let (mark, state, actions) = preset_state(codex(), 0, have, Some(own));
        assert!(actions.is_empty(), "the adapter has a line of its own");
        (mark, state)
    };
    let old = OwnProtocol::Refused {
        needed: "0.167.0".into(),
    };
    let ready = (Mark::Ready, "Bereit · codex im PATH".to_string());
    assert_eq!(state(&Have::Missing, &OwnProtocol::Spoken), ready);
    assert_eq!(state(&Have::OnPath, &OwnProtocol::Spoken), ready);
    assert_eq!(state(&Have::Missing, &old).0, Mark::Partial);
    let (mark, words) = state(&Have::OnPath, &old);
    assert_eq!(mark, Mark::Ready);
    assert!(
        words.starts_with("Bereit über ACP") && words.contains("0.167.0"),
        "{words}"
    );
    assert_eq!(state(&Have::Missing, &OwnProtocol::Missing).0, Mark::Absent);
}

#[test]
fn an_agent_the_app_installed_can_be_removed() {
    let opencode = register::preset("opencode").unwrap();
    let have = installed(opencode.pinned.version(), None);
    let (mark, _, actions) = preset_state(opencode, 3, &have, Some(&OwnProtocol::Spoken));
    assert_eq!((mark, titles(&actions)), (Mark::Ready, vec!["Deinstallieren …"]));
    let found = Found {
        installed: vec![("fast-agent".into(), "Fast".into(), "1.0.0".into())],
        ..Found::default()
    };
    let at = |place: isize| removal::agent_at(usize::try_from(place).unwrap(), &found);
    assert_eq!(at(3), Some(("opencode".into(), "OpenCode".into())));
    assert_eq!(
        at(removal::place_of_installed(0)),
        Some(("fast-agent".into(), "Fast".into()))
    );
    assert_eq!(at(removal::place_of_installed(1)), None);
}

#[test]
fn claude_over_acp_can_be_installed_and_removed_like_the_adapter_of_codex() {
    let line = |have: Have| {
        let found = Found {
            presets: BTreeMap::from([("claude-acp", have)]),
            ..Found::default()
        };
        let lines = fallback_states(&found, &HashMap::new());
        lines.into_iter().find(|(name, _)| name == "Claude über ACP").unwrap().1
    };
    let (mark, _, actions) = line(Have::Missing);
    assert_eq!((mark, titles(&actions)), (Mark::Absent, vec!["Installieren …"]));
    let pinned = register::preset("claude-acp").unwrap().pinned.version();
    let (mark, _, actions) = line(installed(pinned, None));
    assert_eq!((mark, titles(&actions)), (Mark::Ready, vec!["Deinstallieren …"]));
}

#[test]
fn before_the_disk_answered_an_agent_reads_as_looked_for_not_as_missing() {
    let (mark, state) = unknown_state(false);
    assert_eq!(
        (mark, state.as_str()),
        (Mark::Busy, "Umgebung der Login-Shell wird gelesen …")
    );
    assert_eq!(unknown_state(true), (Mark::Busy, "Wird gesucht …".to_string()));
}

#[test]
fn the_registry_being_fetched_shows_how_far_it_got_and_offers_nothing() {
    let (state, actions) = register_state(Some("Lädt das Register …".into()), Some((7, SystemTime::now())));
    assert_eq!(state, "Lädt das Register …");
    assert!(actions.is_empty());
    assert_eq!(register_state(None, None).1.len(), 1, "it can be fetched");
    assert_eq!(register_state(None, Some((7, SystemTime::now()))).1.len(), 2);
}

#[test]
fn claude_is_named_by_its_place() {
    let program = Path::new("/opt/bin/claude");
    assert_eq!(
        claude_state(Some(program), false),
        (Mark::Ready, "Bereit · /opt/bin/claude".to_string())
    );
    assert_eq!(claude_state(None, false).0, Mark::Absent);
    assert_eq!(claude_state(None, true), (Mark::Ready, "Bereit über ACP".to_string()));
}
