//! What the page says of a source and what the user can do about it.

use ide_mac_sources::wire::{Released, Source, Standing};
use splat_i18n::{t, tf};

use crate::host::Pane;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mood {
    Good,
    Warning,
    /// Nothing is wrong, but nothing is read either.
    Quiet,
}

/// What the user does so that a source can be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// macOS asks them.
    Ask,
    /// They change it in System Settings.
    Open(Pane),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Status {
    pub(crate) symbol: &'static str,
    pub(crate) mood: Mood,
    pub(crate) text: String,
    pub(crate) step: Option<Step>,
}

/// Where the user allows `source`; none for one this version does not know.
fn pane(source: Source) -> Option<Pane> {
    match source {
        Source::Calendar => Some(Pane::Calendars),
        Source::Reminders => Some(Pane::Reminders),
        Source::Contacts => Some(Pane::Contacts),
        Source::IMessage | Source::WhatsApp => Some(Pane::FullDiskAccess),
        Source::Unknown => None,
    }
}

pub(crate) fn status(source: Source, standing: Standing) -> Status {
    let has_chats = matches!(source, Source::IMessage | Source::WhatsApp);
    let of = |symbol, mood, text: &str, step| Status {
        symbol,
        mood,
        text: text.to_owned(),
        step,
    };
    match standing {
        Standing::Open => of("checkmark.circle.fill", Mood::Good, t("Erlaubt"), None),
        Standing::Unasked | Standing::Denied if has_chats => of(
            "exclamationmark.triangle.fill",
            Mood::Warning,
            t("Festplattenvollzugriff fehlt"),
            None,
        ),
        Standing::Unasked => of("circle.dashed", Mood::Quiet, t("Noch nicht erlaubt"), Some(Step::Ask)),
        Standing::Denied => of(
            "exclamationmark.triangle.fill",
            Mood::Warning,
            t("In den Systemeinstellungen nicht erlaubt"),
            pane(source).map(Step::Open),
        ),
        Standing::Missing => of(
            "minus.circle",
            Mood::Quiet,
            t("Auf diesem Mac nicht eingerichtet"),
            None,
        ),
        Standing::Changed => Status {
            symbol: "exclamationmark.triangle.fill",
            mood: Mood::Warning,
            text: tf(
                "Speichert anders als erwartet. Bis {} angepasst ist, wird hier nichts gelesen.",
                &[ide_product::NAME],
            ),
            step: None,
        },
        Standing::Unknown => of("questionmark.circle", Mood::Quiet, t("Unbekannt"), None),
    }
}

pub(crate) fn released(released: Released) -> String {
    match released {
        Released { all: true, count: 0 } => t("Alle Chats freigegeben").to_owned(),
        Released { all: true, count: 1 } => t("Alle Chats außer einem freigegeben").to_owned(),
        Released { all: true, count } => tf("Alle Chats außer {} freigegeben", &[&count.to_string()]),
        Released { all: false, count: 0 } => t("Kein Chat freigegeben").to_owned(),
        Released { all: false, count: 1 } => t("1 Chat freigegeben").to_owned(),
        Released { all: false, count } => tf("{} Chats freigegeben", &[&count.to_string()]),
    }
}

/// The beginning of a draft's `text` on one line.
pub(crate) fn beginning(text: &str) -> String {
    const LONGEST: usize = 100;
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", line[..end].trim_end()),
        None => line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_right_says_what_is_missing_and_where_to_give_it() {
        assert_eq!(status(Source::Calendar, Standing::Unasked).step, Some(Step::Ask));
        assert_eq!(
            status(Source::Reminders, Standing::Denied).step,
            Some(Step::Open(Pane::Reminders))
        );
        for source in [Source::IMessage, Source::WhatsApp] {
            let status = status(source, Standing::Denied);
            assert_eq!(status.text, "Festplattenvollzugriff fehlt");
        }
        for source in Source::ALL {
            assert_eq!(status(source, Standing::Open).step, None);
        }
    }

    #[test]
    fn a_changed_file_is_no_missing_right() {
        let status = status(Source::WhatsApp, Standing::Changed);
        assert_eq!((status.mood, status.step), (Mood::Warning, None));
    }

    #[test]
    fn the_summary_tells_exceptions_from_released_chats() {
        let of = |all, count| released(Released { all, count });
        assert_eq!(of(true, 0), "Alle Chats freigegeben");
        assert_eq!(of(true, 3), "Alle Chats außer 3 freigegeben");
        assert_eq!(of(false, 0), "Kein Chat freigegeben");
        assert_eq!(of(false, 3), "3 Chats freigegeben");
    }

    #[test]
    fn a_draft_begins_on_one_line() {
        assert_eq!(beginning("Ja,\n  gerne"), "Ja, gerne");
        assert_eq!(beginning(&"ä".repeat(200)).chars().count(), 101);
    }
}
