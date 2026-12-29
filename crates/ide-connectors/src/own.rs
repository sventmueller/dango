//! What the actions of the app's own connections are called for the user. Agents read the names and descriptions the
//! actions themselves have, and what the user agreed to is marked by those, so the words here change nothing of it.

use splat_i18n::t;

use crate::wire::Kind;
use crate::{feed, mail, sql, web};

/// The title of `action` of a connection of `kind`, and what it does; none where the service names it itself.
pub fn words(kind: &Kind, action: &str) -> Option<(&'static str, &'static str)> {
    Some(match (kind, action) {
        (Kind::Feed, feed::READ) => (
            t("Einträge lesen"),
            t("Liest die Einträge des Feeds mit Titel, Link, Datum und Text."),
        ),
        (Kind::Mail, mail::SEARCH) => (
            t("Mails suchen"),
            t("Findet Mails und zeigt die neuesten 20 mit Absender, Datum, Betreff und dem Anfang des Textes."),
        ),
        (Kind::Mail, mail::READ) => (
            t("Mail lesen"),
            t("Liest eine Mail als Text. Von Anhängen sieht der Agent nur Name, Art und Größe."),
        ),
        (Kind::Mail, mail::FOLDERS) => (t("Ordner auflisten"), t("Zeigt die Ordner des Postfachs.")),
        (Kind::Mail, mail::SEND) => (t("Mail senden"), t("Sendet eine Mail als Text von deiner Adresse.")),
        (Kind::Web, web::READ) => (t("Daten abrufen"), t("Sendet eine GET-Anfrage an den Dienst.")),
        (Kind::Web, web::WRITE) => (
            t("Daten senden"),
            t("Sendet eine POST-, PUT- oder PATCH-Anfrage an den Dienst."),
        ),
        (Kind::Web, web::DELETE) => (t("Daten löschen"), t("Sendet eine DELETE-Anfrage an den Dienst.")),
        (Kind::Database, sql::TABLES) => (
            t("Tabellen auflisten"),
            t("Zeigt die Tabellen und Sichten der Datenbank."),
        ),
        (Kind::Database, sql::TABLE) => (
            t("Tabelle beschreiben"),
            t("Zeigt die Spalten einer Tabelle mit ihren Typen und ihre Verbindungen zu anderen Tabellen."),
        ),
        (Kind::Database, sql::QUERY) => (
            t("Daten abfragen"),
            t("Liest mit einer SQL-Anweisung höchstens 200 Zeilen. Daten ändert sie nicht."),
        ),
        (Kind::Database, sql::EXECUTE) => (
            t("Daten ändern"),
            t("Ändert die Datenbank mit einer SQL-Anweisung. Das lässt sich nicht zurücknehmen."),
        ),
        _ => return None,
    })
}

/// The argument of `action` that holds a statement in a language of its own, which only the user may write where
/// nobody is asked.
pub fn statement(kind: &Kind, action: &str) -> Option<&'static str> {
    (*kind == Kind::Database && matches!(action, sql::QUERY | sql::EXECUTE)).then_some(sql::STATEMENT)
}

/// How the user reads `action`, which its service calls `title`.
pub fn title<'a>(kind: &Kind, action: &'a str, title: Option<&'a str>) -> &'a str {
    let title = title.filter(|title| !title.trim().is_empty());
    words(kind, action).map_or(title.unwrap_or(action), |(title, _)| title)
}

/// What the user reads of what `action` does, which its service describes as `description`.
pub fn about<'a>(kind: &Kind, action: &str, description: &'a str) -> &'a str {
    words(kind, action).map_or(description.trim(), |(_, about)| about)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::Field;
    use crate::wire::{Database, Engine};

    fn database() -> Database {
        Database {
            engine: Engine::Sqlite("/shop.db".into()),
            writable: true,
        }
    }

    #[test]
    fn every_action_of_the_app_has_words_for_the_user_and_no_other_gets_them() {
        for (kind, actions) in [
            (Kind::Feed, feed::actions()),
            (Kind::Mail, mail::actions()),
            (Kind::Web, web::actions()),
            (Kind::Database, sql::actions(&database())),
        ] {
            for action in actions {
                assert!(words(&kind, &action.name).is_some(), "{}", action.name);
                assert!(words(&Kind::Mcp, &action.name).is_none());
                let stated = action.fields.iter().find(|(_, field)| **field == Field::Statement);
                assert_eq!(statement(&kind, &action.name), stated.map(|(name, _)| name.as_str()));
            }
        }
        assert_eq!(title(&Kind::Mcp, "read_feed", Some(" ")), "read_feed");
        assert_eq!(title(&Kind::Mcp, "read_feed", Some("Read")), "Read");
        assert_eq!(about(&Kind::Mcp, "read_feed", " Reads "), "Reads");
    }
}
