//! Extensions in the user's words: what a package holds, its licence, and why something about one failed.

use ide_core::explain::Explain;
use ide_extensions::{Error, Kind, License, Origin};
use splat_i18n::{t, tf};

/// What the page calls `kind`; a language's parts go by one name.
pub fn kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Themes => t("Themes"),
        Kind::IconThemes => t("Dateisymbole"),
        Kind::Snippets => t("Snippets"),
        Kind::Languages | Kind::Grammars => t("Sprachen"),
        Kind::LanguageServers => t("Sprachserver"),
        Kind::ContextServers => t("MCP-Server"),
        Kind::AgentServers => t("Agenten"),
        Kind::SlashCommands => t("Slash-Befehle"),
        Kind::DebugAdapters => t("Debugger"),
        Kind::Docs => t("Dokumentation"),
    }
}

/// The names of `kinds`, each once, separated by commas.
pub fn kinds<'a>(kinds: impl IntoIterator<Item = &'a Kind>) -> String {
    let mut names: Vec<&str> = Vec::new();
    for name in kinds.into_iter().map(|one| kind(*one)) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names.join(", ")
}

pub fn license(license: &License) -> String {
    match license {
        License::Named(name) => (*name).to_owned(),
        License::File(file) => tf("Eigene Lizenz, siehe {}", &[&file.display().to_string()]),
        License::Unknown => t("Lizenz unbekannt").to_owned(),
    }
}

pub fn origin(origin: &Origin) -> String {
    match origin {
        Origin::Gallery => t("Aus der Galerie").to_owned(),
        Origin::Folder { path } | Origin::Archive { path } => tf("Aus {}", &[&path.display().to_string()]),
        Origin::Git { address, revision } => {
            let short: String = revision.chars().take(8).collect();
            tf("Aus {}, Stand {}", &[address, &short])
        }
    }
}

/// Why something failed.
pub fn failure(error: &Error) -> String {
    match error {
        Error::Cancelled => t("Abgebrochen.").to_owned(),
        Error::Network(why) => tf("Der Server ist nicht erreichbar: {}", &[&why.explain()]),
        Error::Refused(why) => tf("Das Paket wurde aus Sicherheitsgründen abgelehnt: {}", &[why]),
        Error::NotAPackage => t("Hier liegt keine Erweiterung: Die Datei „extension.toml“ fehlt.").to_owned(),
        Error::Manifest(why) => tf("Die Beschreibung der Erweiterung ist nicht lesbar: {}", &[why]),
        Error::TooNew { .. } => t("Diese Erweiterung braucht eine neuere Version der App.").to_owned(),
        Error::Mismatch { expected, found } => tf(
            "Geliefert wurde {} statt {}. Es wurde nichts installiert.",
            &[found, expected],
        ),
        Error::NothingUsable(found) if found.is_empty() => {
            t("Diese Erweiterung enthält nichts, was sich hier verwenden lässt.").to_owned()
        }
        Error::NothingUsable(found) => tf(
            "Diese Erweiterung enthält nur Inhalte, die hier nicht verwendet werden: {}.",
            &[&kinds(found)],
        ),
        Error::NotBuilt(_) => {
            t("Diese Quelle enthält nur den Quelltext. Installiere die Erweiterung aus der Galerie.").to_owned()
        }
        Error::Unreadable(why) => tf("Kein Inhalt der Erweiterung ist lesbar: {}", &[why]),
        Error::Damaged(_) => {
            t("Die Dateien wurden nach dem Installieren verändert. Entferne die Erweiterung und installiere sie neu.")
                .to_owned()
        }
        Error::NotInstalled(_) => t("Diese Erweiterung ist nicht mehr installiert.").to_owned(),
        Error::Busy => t("Eine andere App ändert gerade die Erweiterungen. Versuch es gleich noch einmal.").to_owned(),
        Error::Address => t("Das ist keine Git-Adresse, die sich laden lässt.").to_owned(),
        Error::GitMissing => t("Auf diesem Mac fehlt Git.").to_owned(),
        Error::Git(output) => tf("Git meldet: {}", &[output]),
        Error::Io(why) => why.explain(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_languages_parts_are_named_once() {
        assert_eq!(
            kinds(&[Kind::Languages, Kind::Grammars, Kind::Themes]),
            "Sprachen, Themes"
        );
        assert_eq!(kinds(&[]), "");
    }
}
