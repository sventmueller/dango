//! Why an action is greyed, across the socket: the reason crosses as its text and comes back as this process's text
//! of the same key, since the model holds it as a `&'static str`.

use ide_core::json::{Came, Form, List, named_fields};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use splat_i18n::{n, t};

use super::super::model::{Blocked, Scope};

/// Every reason the managements of the paths the server runs give, and what their reports send.
const REASONS: &[&str] = &[
    n("Dieser Agent kann das hier nicht."),
    n("Änderungen gelten sofort."),
    n("Dieser Agent hat keine Ausgabestile."),
    n("Codex schaltet und entfernt Server nur in seiner config.toml."),
    n("Codex ändert Hooks nur in seinen Dateien."),
    n("Codex kennt Rechteprofile statt einzelner Regeln; das Profil steht unter /config."),
    n("Codex hat keine Ausgabestile mehr."),
    n("Codex installiert Plugins nur für alle deine Projekte."),
    n("Codex schaltet Plugins nur in seiner config.toml."),
    n("Neue Versionen holt „Aktualisieren“ beim Marktplatz."),
    n("Diese Codex-Version kann das nicht."),
    n("Remote Control teilt den Codex-Server; ändere das in config.toml."),
    n("OpenCode meldet sich bei einem Server mit „opencode mcp auth“ im Terminal an."),
    n("OpenCode schaltet Skills nur in seiner Konfiguration."),
    n("OpenCode verwaltet seine Plugins in opencode.json."),
    n("OpenCode hat keine Hooks; seine Plugins übernehmen diese Aufgabe."),
    n("OpenCode speichert eine Freigabe, wenn du eine Anfrage immer erlaubst."),
    n("Nur Plugins aus einem Paket lassen sich aktualisieren."),
    n(
        "Claude Code sendet an Anthropic: deine Beschreibung, die ganze Unterhaltung dieser Sitzung mit den Pfaden darin und sein bereinigtes Fehlerprotokoll. Ohne Anthropic-Konto legt es den Bericht stattdessen als ZIP auf diesem Mac ab.",
    ),
    n(
        "Codex sendet an OpenAI: deine Beschreibung und die Protokolle dieser Sitzung, mit den Befehlen und Pfaden darin.",
    ),
];

/// This process's text of the reason `text`; one not in [`REASONS`] reads as the plain refusal, still greyed.
pub(crate) fn known(text: &str) -> &'static str {
    REASONS
        .iter()
        .find(|key| **key == text || t(key) == text)
        .map_or_else(|| t(REASONS[0]), |key| t(key))
}

pub(crate) fn serialize<S: Serializer>(blocked: &Blocked, serializer: S) -> Result<S::Ok, S::Error> {
    blocked.serialize(serializer)
}

pub(crate) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Blocked, D::Error> {
    Ok(Option::<String>::deserialize(deserializer)?.map(|text| known(&text)))
}

named_fields! {
    /// Where a plugin may be installed, or why not there.
    Place { scope: Scope, blocked: Option<String> }
}

/// The same for the places of `PluginCaps`, each with its reason.
pub(crate) mod scoped {
    use super::*;

    pub(crate) fn serialize<S: Serializer>(scopes: &[(Scope, Blocked)], serializer: S) -> Result<S::Ok, S::Error> {
        let places = scopes.iter().map(|(scope, why)| (*scope, why.map(str::to_owned)));
        <List<Place> as Form>::write(&places.collect(), serializer)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<(Scope, Blocked)>, D::Error> {
        let places = ide_core::unknown::readable::<D, Came<Place>>(deserializer)?;
        Ok((places.into_iter())
            .map(|Came((scope, why))| (scope, why.map(|why| known(&why))))
            .collect())
    }
}
