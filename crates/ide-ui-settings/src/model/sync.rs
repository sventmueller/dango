//! The settings sync as the General tab tells of it.

use splat_i18n::{t, tf};

/// What the sync does now, as the settings show it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    Off,
    /// iCloud Drive is off on this Mac.
    NoICloud,
    Running,
    /// Another Mac runs a newer version of the app, whose files this one leaves out.
    Paused,
    /// A settings file of this Mac cannot be read, with why; what it holds stays out until it can.
    Waits(String),
    /// The folder could not be read or written, with why.
    Failed(String),
}

/// The note under the sync's switch for `status`, and whether it warns; `available` is whether the sync can be
/// turned on at all.
pub fn note(status: &Status, available: bool) -> (String, bool) {
    match status {
        _ if !available => (
            t("iCloud Drive ist auf diesem Mac aus. Schalte es in den Systemeinstellungen ein, oder wähle einen Ordner.")
                .to_string(),
            false,
        ),
        Status::Off => (String::new(), false),
        Status::NoICloud => (t("iCloud Drive ist auf diesem Mac aus.").to_string(), true),
        Status::Running => (
            t("Gleicht ab. Pfade, lokale Adressen und Zustimmungen bleiben auf diesem Mac.").to_string(),
            false,
        ),
        Status::Paused => (
            tf(
                "Abgleich pausiert: Ein anderer Mac nutzt eine neuere Version. Aktualisiere {} auf diesem Mac.",
                &[ide_product::NAME],
            ),
            true,
        ),
        Status::Waits(why) => (tf("Ein Teil des Abgleichs wartet. {}", &[why]), true),
        Status::Failed(why) => (
            tf(
                "Abgleich fehlgeschlagen: {}. Erlaube den Zugriff auf iCloud Drive oder wähle den Ordner selbst.",
                &[why],
            ),
            true,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sync_that_cannot_run_says_how_to_turn_it_on_without_warning() {
        let (text, warns) = note(&Status::Running, false);
        assert!(
            text.starts_with("iCloud Drive ist auf diesem Mac aus. Schalte"),
            "{text}"
        );
        assert!(!warns);
    }

    #[test]
    fn a_sync_that_cannot_run_hides_even_a_failure() {
        for status in [Status::Off, Status::Paused, Status::Failed("kein Zugriff".into())] {
            let (text, warns) = note(&status, false);
            assert!(!warns, "{status:?}");
            assert!(!text.contains("kein Zugriff"), "{text}");
        }
    }

    #[test]
    fn a_pause_names_the_app_to_update() {
        let (text, _) = note(&Status::Paused, true);
        assert!(text.contains(ide_product::NAME), "{text}");
        assert_eq!(Status::default(), Status::Off);
    }

    #[test]
    fn only_what_keeps_the_sync_from_working_warns() {
        assert_eq!(note(&Status::Off, true), (String::new(), false));
        assert!(!note(&Status::Running, true).1);
        assert!(note(&Status::NoICloud, true).1);
        assert!(note(&Status::Paused, true).1);
        let (text, warns) = note(&Status::Waits("unlesbar".into()), true);
        assert!(warns && text.contains("unlesbar"), "{text}");
        let (text, warns) = note(&Status::Failed("kein Zugriff".into()), true);
        assert!(warns && text.contains("kein Zugriff"), "{text}");
    }
}
