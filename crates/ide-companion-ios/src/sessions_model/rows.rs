//! What the row of a session says and does, and what ending the session asks.

use ide_companion::{Action, Kind, OrderAct, Session, Status};
use splat_i18n::{t, tf};

use crate::tab_state::Standing;
use crate::words::{closes_terminal, lowercase_first, session_detail, session_name, status_word};

/// Whether the row of `session`, standing as `standing`, opens a screen: a stopped terminal has none to show.
pub(crate) fn opens_at(session: &Session, standing: Standing) -> bool {
    match standing {
        Standing::Runs => true,
        Standing::Stopped => session.kind != Kind::Terminal,
        Standing::Locked => false,
    }
}

/// The second line of `session`'s row, standing as `standing`.
pub(crate) fn line(session: &Session, standing: Standing) -> String {
    match standing {
        Standing::Locked => t("Ordner nicht vertraut").to_owned(),
        Standing::Stopped => lowercase_first(t("Gestoppt")),
        Standing::Runs if session.detail.is_empty() => status_word(session.status),
        // The Mac's line of an order starts with where it stands, such as "Erledigt".
        Standing::Runs if session.kind == Kind::Order => session.detail.clone(),
        Standing::Runs => format!("{} · {}", status_word(session.status), session_detail(session)),
    }
}

/// The second line of a row for a thread asked for on `server`, or on the Mac, that is not listed yet.
pub(crate) fn awaited_line(status: Status, server: Option<&str>) -> String {
    match (status, server) {
        (Status::Failed, Some(server)) => tf(
            "Der Thread wurde auf {} nicht geöffnet. Tippen zum Entfernen.",
            &[server],
        ),
        (Status::Failed, None) => t("Der Mac hat den Thread nicht geöffnet. Tippen zum Entfernen.").to_owned(),
        (_, Some(server)) => tf("Wird auf {} erstellt …", &[server]),
        (_, None) => t("Wird auf dem Mac erstellt …").to_owned(),
    }
}

/// The item of a session's context menu that ends it, and its symbol.
pub(crate) fn end_item(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Terminal => (t("Terminal schließen"), "xmark"),
        Kind::Agent => (t("Agent schließen"), "xmark"),
        Kind::Order => (t("Auftrag löschen"), "trash"),
    }
}

/// The question before a session ends, and the command that ends it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ending {
    pub(crate) title: String,
    pub(crate) message: String,
    pub(crate) button: &'static str,
    pub(crate) action: Action,
}

impl Ending {
    /// How `session` ends, which runs on `server` or on the Mac itself.
    pub(crate) fn of(session: &Session, server: Option<&str>) -> Ending {
        let id = session.id.clone();
        if session.kind == Kind::Order {
            return Ending {
                title: tf("„{}“ löschen?", &[&session.title]),
                message: t(
                    "Ein offener Auftrag wird abgebrochen, ein abgeschlossener samt Protokoll und Berichten gelöscht.",
                )
                .to_owned(),
                button: t("Löschen"),
                action: Action::Order {
                    session: id,
                    act: OrderAct::Delete,
                },
            };
        }
        Ending {
            title: tf("„{}“ schließen?", &[&session_name(session)]),
            message: match (session.kind, server) {
                (Kind::Terminal, server) => closes_terminal(server),
                (_, Some(server)) => tf(
                    "Der Agent schließt auf {}. Woran er gerade arbeitet, bricht ab.",
                    &[server],
                ),
                (_, None) => t("Der Agent schließt auf dem Mac. Woran er gerade arbeitet, bricht ab.").to_owned(),
            },
            button: t("Schließen"),
            action: Action::Close { session: id },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::samples::{agent, terminal};
    use super::*;

    #[test]
    fn a_row_says_what_keeps_a_session_from_running_before_its_status() {
        let mut thread = agent("a-1");
        thread.detail = "Reads files".into();
        assert_eq!(line(&thread, Standing::Locked), t("Ordner nicht vertraut"));
        assert_eq!(line(&thread, Standing::Stopped), lowercase_first(t("Gestoppt")));
        let running = format!("{} · Reads files", status_word(Status::Idle));
        assert_eq!(line(&thread, Standing::Runs), running);
        thread.detail.clear();
        assert_eq!(line(&thread, Standing::Runs), status_word(Status::Idle));
        let order = Session {
            kind: Kind::Order,
            detail: "Erledigt".into(),
            ..thread
        };
        assert_eq!(line(&order, Standing::Runs), "Erledigt");
    }

    #[test]
    fn a_stopped_thread_opens_and_a_stopped_terminal_does_not() {
        assert!(opens_at(&agent("a"), Standing::Stopped));
        assert!(!opens_at(&terminal("t"), Standing::Stopped));
        assert!(opens_at(&terminal("t"), Standing::Runs));
        assert!(!opens_at(&agent("a"), Standing::Locked));
    }

    #[test]
    fn a_thread_asked_for_names_where_it_is_opened_and_that_it_was_not() {
        assert!(awaited_line(Status::Running, Some("box")).contains("box"));
        assert!(awaited_line(Status::Failed, Some("box")).contains("box"));
        assert_ne!(awaited_line(Status::Running, None), awaited_line(Status::Failed, None));
    }

    #[test]
    fn an_order_is_deleted_and_everything_else_closed() {
        let thread = Ending::of(&agent("a"), Some("box"));
        assert_eq!(thread.action, Action::Close { session: "a".into() });
        assert!(thread.message.contains("box"));
        assert_eq!(Ending::of(&terminal("t"), None).message, closes_terminal(None));
        let order = Session {
            kind: Kind::Order,
            ..agent("o")
        };
        let act = OrderAct::Delete;
        assert_eq!(
            Ending::of(&order, None).action,
            Action::Order {
                session: "o".into(),
                act
            }
        );
        assert_ne!(end_item(Kind::Order), end_item(Kind::Agent));
    }
}
