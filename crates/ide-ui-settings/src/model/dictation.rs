//! What the Dictation tab says about the API keys and the fn key.

use ide_ui_dictation::FnState;
use splat_i18n::{t, tf};

/// Where a provider's API key is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyPlace {
    /// The keychain has not answered yet.
    Loading,
    Keychain,
    /// Lowspeak keeps one, which can be taken over.
    Lowspeak,
    Nowhere,
}

impl KeyPlace {
    /// The line that says where the key of the provider `name` is.
    pub fn line(self, name: &str) -> String {
        match self {
            KeyPlace::Loading => tf("{}: wird aus dem Schlüsselbund geladen …", &[name]),
            KeyPlace::Keychain => tf("{}: im Schlüsselbund", &[name]),
            KeyPlace::Lowspeak => tf("{}: in Lowspeak", &[name]),
            KeyPlace::Nowhere => tf("{}: kein Schlüssel", &[name]),
        }
    }

    /// The title of the button that changes the key.
    pub fn action(self) -> &'static str {
        match self {
            KeyPlace::Loading | KeyPlace::Keychain => t("Ändern …"),
            KeyPlace::Lowspeak => t("Schlüssel übernehmen …"),
            KeyPlace::Nowhere => t("Eingeben …"),
        }
    }
}

/// The note under the switch for fn; empty while there is nothing to say.
pub fn fn_note(state: FnState) -> String {
    match state {
        FnState::Off => String::new(),
        FnState::NotAsked => {
            t("fn braucht die Freigabe für Bedienungshilfen; macOS fragt danach nach dem ersten Diktat.").to_string()
        }
        FnState::Refused => t("fn bleibt aus, bis die Freigabe für Bedienungshilfen erteilt ist.").to_string(),
        FnState::LowspeakHasIt => tf(
            "Lowspeak läuft und diktiert mit fn; in {} dann mit dem Mikrofon oder dem Kurzbefehl.",
            &[ide_product::NAME],
        ),
        FnState::Ready => t("fn halten und sprechen, zweimal tippen diktiert freihändig.").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_lowspeak_keeps_is_offered_for_taking_over() {
        assert_eq!(KeyPlace::Lowspeak.action(), "Schlüssel übernehmen …");
        assert_eq!(KeyPlace::Nowhere.action(), "Eingeben …");
        assert_eq!(KeyPlace::Keychain.line("Groq"), "Groq: im Schlüsselbund");
    }

    #[test]
    fn fn_is_explained_in_every_state_but_off() {
        assert!(fn_note(FnState::Off).is_empty());
        for state in [
            FnState::NotAsked,
            FnState::Refused,
            FnState::LowspeakHasIt,
            FnState::Ready,
        ] {
            assert!(!fn_note(state).is_empty(), "{state:?} says nothing");
        }
        assert!(fn_note(FnState::LowspeakHasIt).contains(ide_product::NAME));
    }
}
