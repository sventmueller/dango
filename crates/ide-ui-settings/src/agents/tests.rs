use ide_acp::register;

use super::*;

#[test]
fn an_action_without_a_sender_has_no_tag() {
    assert_eq!(tag(None), -1);
}

fn codex() -> &'static Preset {
    register::preset("codex-acp").unwrap()
}

#[test]
fn an_installed_preset_offers_its_newer_version_and_the_way_back() {
    let have = |version: &str, previous: Option<&str>| Have::Installed {
        version: version.into(),
        previous: previous.map(Into::into),
    };
    let pinned = codex().pinned.version();
    let (mark, state, actions) = preset_state(codex(), 3, &have("0.0.1", Some("0.0.0")));
    assert_eq!((mark, state.as_str()), (Mark::Ready, "Bereit · Version 0.0.1"));
    let titles: Vec<&str> = actions.iter().map(|(title, ..)| title.as_str()).collect();
    assert_eq!(titles, [&format!("Auf {pinned} aktualisieren"), "Zurück zu 0.0.0"]);
    assert!(actions.iter().all(|(.., tag)| *tag == 3));
    assert!(preset_state(codex(), 3, &have(pinned, None)).2.is_empty());
}

#[test]
fn a_preset_whose_program_lacks_the_adapter_is_there_in_part() {
    let missing = |cli| Have::Missing { cli, claude: false };
    assert_eq!(preset_state(codex(), 0, &missing(true)).0, Mark::Partial);
    let (mark, _, actions) = preset_state(codex(), 0, &missing(false));
    assert_eq!((mark, actions.len()), (Mark::Absent, 1), "it can be installed");
    let have = Have::Missing {
        cli: true,
        claude: true,
    };
    let fallback = register::preset("claude-acp").unwrap();
    assert_eq!(preset_state(fallback, 0, &have).0, Mark::Absent);
    assert_eq!(preset_state(codex(), 0, &Have::OnPath).0, Mark::Ready);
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
        claude_state(Some(program)),
        (Mark::Ready, "Bereit · /opt/bin/claude".to_string())
    );
    assert_eq!(claude_state(None).0, Mark::Absent);
}
