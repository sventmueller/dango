//! What the tab of edit prediction says about the provider, Copilot and the local model, and the exclusions as the
//! field holds them.

use ide_predict::copilot::Account;
use ide_ui_editor::predict::model::Choice;
use ide_ui_editor::predict::provider::CopilotState;
use splat_i18n::{t, tf};

/// What the tab says about `choice`; `remote` is the address of a local provider's server that is not on this Mac.
pub fn about(choice: Choice, remote: Option<&str>) -> String {
    match (choice, remote) {
        (Choice::Off, _) => t("Ohne Anbieter macht der Editor keine Vorschläge beim Tippen.").to_string(),
        (Choice::Copilot, _) => {
            t("Der Code geht an GitHub. Copilot braucht ein Abo; die kostenlose Stufe hat ein Kontingent.").to_string()
        }
        (_, Some(url)) => tf("Der Code geht an {}.", &[url]),
        (Choice::Ollama | Choice::LmStudio, None) => t(
            "Ein Fill-in-the-Middle-Modell auf diesem Mac: Der Code verlässt den Mac nicht. Tempo und Qualität hängen vom Modell ab.",
        )
        .to_string(),
    }
}

/// The line about Copilot and the title of its button, if it has one; `folder` is whether there is a folder whose
/// Copilot the tab shows, `state` where that Copilot stands.
pub fn copilot_line(folder: bool, state: Option<CopilotState>) -> (String, Option<&'static str>) {
    if !folder {
        return (
            t("Öffne einen vertrauten Ordner, um Copilot zu starten.").to_string(),
            None,
        );
    }
    match state {
        None | Some(CopilotState::NotStarted) => (t("Nicht gestartet.").to_string(), Some(t("Starten"))),
        Some(CopilotState::Starting | CopilotState::Running(None | Some(Account::Starting))) => {
            (t("Copilot startet …").to_string(), None)
        }
        Some(CopilotState::Missing) => (
            t("Der Sprachserver von Copilot ist nicht installiert.").to_string(),
            Some(t("Installieren")),
        ),
        Some(CopilotState::Installing(progress)) => (progress, Some(t("Abbrechen"))),
        Some(CopilotState::Running(Some(Account::NeedsSignIn))) => {
            (t("Nicht angemeldet.").to_string(), Some(t("Anmelden …")))
        }
        Some(CopilotState::Running(Some(Account::SignedIn { user }))) => {
            (tf("Angemeldet als {}.", &[&user]), Some(t("Abmelden")))
        }
        Some(CopilotState::Running(Some(Account::NoSubscription { user }))) => {
            (tf("Copilot: {} hat kein Copilot-Abo", &[&user]), Some(t("Abmelden")))
        }
        Some(CopilotState::Failed(message) | CopilotState::Running(Some(Account::Unavailable(message)))) => {
            (message, Some(t("Starten")))
        }
    }
}

/// What the tab says under the model of `choice`; `model` is the local provider's model, `None` without one.
pub fn model_note(choice: Choice, model: Option<&str>) -> String {
    let Some(model) = model else {
        return String::new();
    };
    if model.trim().is_empty() {
        t("Wähle ein Modell, das Fill-in-the-Middle kann.").to_string()
    } else if choice == Choice::LmStudio && ide_predict::fim::Family::of(model).is_none() {
        t("Dieses Modell gehört zu keiner bekannten Fill-in-the-Middle-Familie; Vorschläge können ausbleiben.")
            .to_string()
    } else {
        String::new()
    }
}

/// The file name patterns in the field's text `text`, separated by commas.
pub fn patterns(text: &str) -> Vec<String> {
    text.split(',')
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_patterns_are_trimmed_and_empty_ones_dropped() {
        assert_eq!(patterns(" .env* , ,*.pem,"), [".env*", "*.pem"]);
        assert!(patterns("").is_empty());
    }

    #[test]
    fn a_local_server_off_the_mac_is_named() {
        assert_eq!(
            about(Choice::Ollama, Some("http://gpu:11434")),
            "Der Code geht an http://gpu:11434."
        );
        assert!(about(Choice::Ollama, None).contains("verlässt den Mac nicht"));
        assert!(about(Choice::Copilot, Some("http://gpu:11434")).contains("GitHub"));
    }

    #[test]
    fn copilot_offers_what_its_state_allows() {
        assert_eq!(copilot_line(false, None).1, None);
        assert_eq!(copilot_line(true, None).1, Some("Starten"));
        assert_eq!(copilot_line(true, Some(CopilotState::Missing)).1, Some("Installieren"));
        let signed_in = CopilotState::Running(Some(Account::SignedIn { user: "octo".into() }));
        assert_eq!(
            copilot_line(true, Some(signed_in)),
            ("Angemeldet als octo.".to_string(), Some("Abmelden"))
        );
        assert_eq!(copilot_line(true, Some(CopilotState::Starting)).1, None);
    }

    #[test]
    fn the_model_note_asks_for_a_model_and_warns_of_an_unknown_family() {
        assert_eq!(model_note(Choice::Copilot, None), "");
        assert!(model_note(Choice::Ollama, Some(" ")).starts_with("Wähle"));
        assert!(model_note(Choice::LmStudio, Some("no-such-family")).starts_with("Dieses Modell"));
    }

    #[test]
    fn only_lm_studio_warns_of_an_unknown_family_and_a_known_one_needs_no_note() {
        assert_eq!(model_note(Choice::Ollama, Some("no-such-family")), "");
        assert_eq!(model_note(Choice::LmStudio, Some("Qwen2.5-Coder-7B")), "");
        assert_eq!(model_note(Choice::LmStudio, Some("starcoder2:3b")), "");
        assert!(model_note(Choice::LmStudio, Some("")).starts_with("Wähle"));
    }

    #[test]
    fn without_a_provider_nothing_leaves_the_mac() {
        assert!(about(Choice::Off, None).starts_with("Ohne Anbieter"));
        assert!(about(Choice::Off, Some("http://gpu:11434")).starts_with("Ohne Anbieter"));
        assert_eq!(
            about(Choice::LmStudio, Some("http://box:1234")),
            "Der Code geht an http://box:1234."
        );
        assert!(about(Choice::LmStudio, None).contains("verlässt den Mac nicht"));
    }

    #[test]
    fn copilot_while_it_starts_offers_nothing() {
        for state in [
            CopilotState::Starting,
            CopilotState::Running(None),
            CopilotState::Running(Some(Account::Starting)),
        ] {
            assert_eq!(copilot_line(true, Some(state)), ("Copilot startet …".to_string(), None));
        }
        assert_eq!(
            copilot_line(true, Some(CopilotState::NotStarted)),
            ("Nicht gestartet.".to_string(), Some("Starten"))
        );
    }

    #[test]
    fn copilot_says_its_own_words_for_progress_and_failure() {
        assert_eq!(
            copilot_line(true, Some(CopilotState::Installing("42 %".into()))),
            ("42 %".to_string(), Some("Abbrechen"))
        );
        assert_eq!(
            copilot_line(true, Some(CopilotState::Failed("kaputt".into()))),
            ("kaputt".to_string(), Some("Starten"))
        );
        let unavailable = CopilotState::Running(Some(Account::Unavailable("gesperrt".into())));
        assert_eq!(
            copilot_line(true, Some(unavailable)),
            ("gesperrt".to_string(), Some("Starten"))
        );
    }

    #[test]
    fn copilot_can_be_started_again_after_it_failed() {
        let failed = CopilotState::Failed("kaputt".into());
        assert_eq!(
            copilot_line(true, Some(failed)),
            ("kaputt".to_string(), Some("Starten"))
        );
        let down = CopilotState::Running(Some(Account::Unavailable("weg".into())));
        assert_eq!(copilot_line(true, Some(down)), ("weg".to_string(), Some("Starten")));
    }

    #[test]
    fn copilot_offers_sign_in_and_out_by_its_account() {
        assert_eq!(
            copilot_line(true, Some(CopilotState::Running(Some(Account::NeedsSignIn)))),
            ("Nicht angemeldet.".to_string(), Some("Anmelden …"))
        );
        let none = CopilotState::Running(Some(Account::NoSubscription { user: "octo".into() }));
        assert_eq!(
            copilot_line(true, Some(none)),
            ("Copilot: octo hat kein Copilot-Abo".to_string(), Some("Abmelden"))
        );
    }

    #[test]
    fn without_a_folder_copilot_asks_for_one_whatever_its_state() {
        let (text, button) = copilot_line(false, Some(CopilotState::Missing));
        assert!(text.starts_with("Öffne einen vertrauten Ordner"));
        assert_eq!(button, None);
    }

    #[test]
    fn patterns_keep_inner_spaces_and_single_entries() {
        assert_eq!(patterns("my file.txt"), ["my file.txt"]);
        assert_eq!(patterns(",,,"), Vec::<String>::new());
        assert_eq!(patterns("a,b"), ["a", "b"]);
    }
}
