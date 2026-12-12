use std::os::unix::fs::PermissionsExt;

use super::*;

#[test]
fn an_action_without_a_sender_has_no_tag() {
    assert_eq!(tag(None), -1);
}

#[test]
fn a_preset_being_installed_shows_how_far_it_got_and_offers_nothing() {
    let preset = &PRESETS[0];
    let progress = RefCell::new(HashMap::from([(preset.id.to_string(), "Lädt 40 %".to_string())]));
    let (mark, state, actions) = preset_state(preset, 0, &[], &progress);
    assert_eq!(mark, Mark::Busy);
    assert_eq!(state, "Lädt 40 %");
    assert!(actions.is_empty());
}

#[test]
fn the_registry_being_fetched_shows_how_far_it_got_and_offers_nothing() {
    let progress = RefCell::new(HashMap::from([(String::new(), "Lädt das Register …".to_string())]));
    let (state, actions) = register_state(&progress);
    assert_eq!(state, "Lädt das Register …");
    assert!(actions.is_empty());
}

#[test]
fn claude_on_the_login_shells_path_is_ready_and_named_by_its_place() {
    let dir = ide_core::testing::scratch("agents-claude");
    let program = dir.join("claude");
    std::fs::write(&program, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let env = [("PATH".to_string(), dir.path().display().to_string())];
    let (mark, state) = claude_state(&env);
    assert_eq!(mark, Mark::Ready);
    assert_eq!(
        state,
        format!("Bereit · {}", ide_ui_common::panel::display_path(&program))
    );
}
