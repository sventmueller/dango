//! What the errors of the document model say to the user.

use ide_core::explain::Explain;
use splat_i18n::{t, tf};

use crate::{EditError, PositionError, ReadOnly, SaveError};

impl Explain for ReadOnly {
    fn explain(&self) -> String {
        match self {
            ReadOnly::Binary => t("Die Datei enthält Binärdaten und wird nie gesichert."),
            ReadOnly::Undecodable => t("Die Kodierung der Datei ist unbekannt; sie wird nie gesichert."),
            ReadOnly::Protected => t("Die Datei ist schreibgeschützt."),
            ReadOnly::Copy => t("Die Datei ist eine Kopie vom Server, und kein Weg zu ihm ist offen."),
            ReadOnly::ProtectedThere => t("Die Datei ist auf dem Server schreibgeschützt."),
            ReadOnly::Requested => t("Das Dokument ist schreibgeschützt."),
            ReadOnly::Large => t(
                "Diese Datei ist sehr groß und deshalb schreibgeschützt geöffnet, ohne Syntaxhervorhebung, Einklappen und Sprachserver.",
            ),
            ReadOnly::LongLines => t(
                "Diese Datei hat sehr lange Zeilen und ist deshalb schreibgeschützt geöffnet, ohne Syntaxhervorhebung, Einklappen und Sprachserver.",
            ),
        }
        .to_string()
    }
}

impl Explain for SaveError {
    fn explain(&self) -> String {
        match self {
            SaveError::NoPath => t("Das Dokument hat noch keine Datei.").to_string(),
            SaveError::ReadOnly(why) => why.explain(),
            SaveError::ChangedOnDisk => t("Die Datei wurde inzwischen außerhalb geändert.").to_string(),
            SaveError::Unmappable(found) => tf(
                "„{}“ lässt sich in {} nicht sichern. Entferne das Zeichen oder wandle die Datei in UTF-8 um.",
                &[&found.character.to_string(), found.charset.label()],
            ),
            SaveError::Io(error) => error.explain(),
        }
    }
}

impl Explain for EditError {
    fn explain(&self) -> String {
        match self {
            EditError::ReadOnly(why) => why.explain(),
            EditError::Position(error) => error.explain(),
        }
    }
}

impl Explain for PositionError {
    fn explain(&self) -> String {
        tf("Die Stelle liegt außerhalb des Textes: {}", &[&self.to_string()])
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    #[test]
    fn a_failed_save_says_why_in_words() {
        let full = io::Error::from(io::ErrorKind::StorageFull);
        assert_eq!(
            SaveError::Io(io::Error::from(io::ErrorKind::StorageFull)).explain(),
            full.explain()
        );
        assert!(!SaveError::ReadOnly(ReadOnly::Binary).explain().contains("Binary"));
    }
}
