//! What the dictations ask of the app: their choices in the app's settings (E103), what the state file remembers of
//! fn's permission, and the keys in the keychain. Lowspeak's own choices are taken over once, when the user agrees.

use std::sync::Arc;
use std::time::Duration;

use ide_core::explain::Explain;
use ide_core::settings::{Declared, Key, Settings, Sharing, State, StateKey};
use ide_secrets::{Bounded, Keychain, Memory, SecretError};
use ide_ui_dictation::choices::{Stored, defaults};
use ide_ui_dictation::{Refused, Secrets};
use lowspeak::dictation::Choices;

/// The settings of dictation, for the registry of every setting.
pub(crate) const SETTINGS: &[Declared] = &[
    DICTATION.declared(),
    LOWSPEAK_OFFERED.declared(),
    DICTATE_WITH_FN.declared(),
];

/// The app's dictation choices.
const DICTATION: Key<Stored> = Key::user("dictation", Sharing::Shared, Stored::default);

/// Lowspeak's choices were offered for taking over and the user answered; the offer does not come again.
const LOWSPEAK_OFFERED: Key<bool> = Key::user("dictationLowspeakOffered", Sharing::PerMac, || false);

/// Dictating with fn while Lowspeak does not run (E13); macOS's Accessibility permission is asked for only after the
/// first dictation.
pub(crate) const DICTATE_WITH_FN: Key<bool> = Key::user("dictationWithFn", Sharing::Shared, || true);

/// The app asked macOS for the Accessibility permission once; asking again is the user's choice in the settings.
const ASKED: StateKey<bool> = StateKey::new("dictationAccessibilityAsked", || false);

pub(crate) fn in_settings(settings: &Settings) -> Choices {
    Choices::from(&settings.get(&DICTATION))
}

/// The app's choices as the settings file has them now.
pub(crate) fn current() -> Choices {
    in_settings(&Settings::load_user())
}

/// Changes the app's choices with `change` and writes them.
pub(crate) fn change(change: impl FnOnce(&mut Choices)) -> std::io::Result<()> {
    let mut settings = Settings::load_user();
    let mut choices = in_settings(&settings);
    change(&mut choices);
    settings.set(&DICTATION, &Stored::from(&choices))
}

/// Whether Lowspeak's choices wait to be offered: the user never answered, and Lowspeak has some other than its
/// defaults, which are the app's too.
pub(crate) fn lowspeak_offer(settings: &Settings, lowspeak: &Choices) -> bool {
    !settings.get(&LOWSPEAK_OFFERED) && *lowspeak != defaults()
}

/// Answers the offer: `take` copies Lowspeak's choices into the app's settings.
pub(crate) fn answer_offer(settings: &mut Settings, lowspeak: &Choices, take: bool) -> std::io::Result<()> {
    if take {
        settings.set(&DICTATION, &Stored::from(lowspeak))?;
    }
    settings.set(&LOWSPEAK_OFFERED, &true)
}

/// Whether the app asked macOS for the Accessibility permission.
pub(crate) fn permission_asked() -> bool {
    State::load_user().get(&ASKED)
}

/// Keeps that the app asked macOS for the Accessibility permission.
pub(crate) fn remember_permission_asked() {
    let mut stored = State::load_user();
    if let Err(error) = stored.set(&ASKED, &true) {
        crate::diag::report("dictation", error);
    }
}

/// The shortcut of the menu item, as macOS writes shortcuts.
pub(crate) fn shortcut() -> String {
    let (keymap, _) = ide_keymap::Keymap::load(&ide_keymap::Keymap::user_path());
    keymap
        .key("dictation.toggle")
        .map(ide_ui_dictation::written_shortcut)
        .unwrap_or_default()
}

/// Whether the self-test drives the app.
pub(crate) fn selftest() -> bool {
    cfg!(feature = "selftest") && std::env::var_os("IDE_SELFTEST").is_some()
}

/// The keychain under the app's identity; the self-test keeps keys in memory instead.
pub(crate) fn secrets() -> Arc<dyn Secrets> {
    let store: Arc<dyn ide_secrets::SecretStore> = if selftest() {
        Arc::new(Memory::default())
    } else {
        ide_secrets::debug_store().unwrap_or_else(|| Arc::new(Keychain::of_app()))
    };
    Arc::new(Keys(Bounded::new(store)))
}

struct Keys(Bounded);

fn refused(error: SecretError) -> Refused {
    Refused {
        reason: error.to_string(),
        explained: error.explain(),
    }
}

impl Secrets for Keys {
    fn get(&self, account: &str, limit: Option<Duration>) -> Option<Result<Option<String>, Refused>> {
        self.0.get(account, limit).map(|read| read.map_err(refused))
    }

    fn when(&self, account: &str, then: Box<dyn FnOnce() + Send>) {
        self.0.when(account, then);
    }

    fn write(&self, account: &str, secret: Option<&str>, limit: Duration) -> Option<Result<(), Refused>> {
        self.0
            .write(account, secret, limit)
            .map(|written| written.map_err(refused))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lowspeak::models::{Language, LocalModel, TranscriptionMode};

    /// A folder of its own and the settings file in it.
    fn scratch(name: &str) -> (ide_core::testing::Scratch, std::path::PathBuf) {
        let dir = ide_core::testing::scratch(&format!("dictation-choices-{name}"));
        let path = dir.join("settings.json");
        (dir, path)
    }

    fn lowspeaks() -> Choices {
        let mut choices = defaults();
        choices.settings.mode = TranscriptionMode::Local;
        choices.settings.local_model = LocalModel::ParakeetUltra;
        choices.vocabulary = vec!["Kubernetes".into()];
        choices
    }

    #[test]
    fn nothing_stored_gives_lowspeaks_defaults_and_what_is_stored_comes_back() {
        let (_dir, path) = scratch("roundtrip");
        let mut settings = Settings::load(path.clone());
        assert_eq!(in_settings(&settings), defaults());
        settings.set(&DICTATION, &Stored::from(&lowspeaks())).unwrap();
        assert_eq!(in_settings(&Settings::load(path)), lowspeaks());
    }

    #[test]
    fn the_entry_keeps_its_names_and_an_unknown_one_falls_back_alone() {
        let (_dir, path) = scratch("unknown");
        std::fs::write(
            &path,
            r#"{"dictation": {"mode": "local", "localModel": "telepathy", "language": "de",
                "microphone": {"id": "usb", "name": "Headset"}, "vocabulary": ["Postgres", "postgres", "<x>"]}}"#,
        )
        .unwrap();
        let choices = in_settings(&Settings::load(path));
        assert_eq!(choices.settings.mode, TranscriptionMode::Local);
        assert_eq!(choices.settings.local_model, LocalModel::LargeV3Turbo);
        assert_eq!(choices.settings.language, Language::De);
        assert_eq!(choices.microphone.map(|m| m.id).as_deref(), Some("usb"));
        assert_eq!(choices.vocabulary, ["Postgres", "x"]);
        let names: Vec<&str> = SETTINGS.iter().map(|setting| setting.name).collect();
        assert_eq!(names, ["dictation", "dictationLowspeakOffered", "dictationWithFn"]);
    }

    #[test]
    fn lowspeaks_choices_are_offered_once_and_only_when_they_differ_from_the_defaults() {
        let (_dir, path) = scratch("offer");
        let mut settings = Settings::load(path.clone());
        assert!(!lowspeak_offer(&settings, &defaults()));
        assert!(lowspeak_offer(&settings, &lowspeaks()));
        answer_offer(&mut settings, &lowspeaks(), false).unwrap();
        assert!(!lowspeak_offer(&settings, &lowspeaks()));
        assert_eq!(in_settings(&settings), defaults());

        let (_dir, path) = scratch("offer-taken");
        let mut settings = Settings::load(path);
        answer_offer(&mut settings, &lowspeaks(), true).unwrap();
        assert!(!lowspeak_offer(&settings, &lowspeaks()));
        assert_eq!(in_settings(&settings), lowspeaks());
    }
}
