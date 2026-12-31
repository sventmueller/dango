//! What a refusal says: to an agent in English, to the user in their language.

use ide_core::explain::Explain;
use splat_i18n::{t, tf};

use crate::wire::{Basis, Change, EventText, MessageApp, Place, Refused, ReminderText, Source, Standing, Thing};

/// The name of `source` as the user knows it.
pub fn name(source: Source) -> &'static str {
    match source {
        Source::Calendar => t("Kalender"),
        Source::Reminders => t("Erinnerungen"),
        Source::Contacts => t("Kontakte"),
        Source::IMessage => t("Nachrichten"),
        Source::WhatsApp => "WhatsApp",
        Source::Unknown => t("Unbekannt"),
    }
}

pub fn app_name(app: MessageApp) -> &'static str {
    name(app.source())
}

impl Refused {
    /// What an agent reads.
    pub fn told(&self) -> String {
        match self {
            Refused::Caller => {
                "This server may not read messages, calendar, reminders and contacts of this Mac; the user has to restart it.".into()
            }
            Refused::Role => {
                "Only the user's central workspace reads messages, calendar, reminders and contacts of this Mac.".into()
            }
            Refused::Unswitched => {
                "The user has not switched this on for the central workspace's automations; they do so in the settings under Mac-Quellen.".into()
            }
            Refused::Chat => "The user has not released a chat of this id. `chats` lists the released ones.".into(),
            Refused::Standing { source, standing } => {
                let source = match source {
                    Source::Calendar => "the calendar",
                    Source::Reminders => "the reminders",
                    Source::Contacts => "the contacts",
                    Source::IMessage => "Messages",
                    Source::WhatsApp => "WhatsApp",
                    Source::Unknown => "this source",
                };
                match standing {
                    Standing::Missing => format!("There is nothing of {source} on this Mac."),
                    Standing::Changed => format!("The files of {source} changed, so this version cannot read them."),
                    _ => format!(
                        "macOS does not let {source} be read yet. The user allows it in the settings under Mac-Quellen."
                    ),
                }
            }
            Refused::Layout { missing, .. } => {
                format!("The app keeps its messages in a way this version does not know: {missing} is missing. Nothing was read.")
            }
            Refused::NotKept => "The choice of chats cannot be kept safely on this Mac, so no messages are read.".into(),
            Refused::NotLogged => "The query could not be written into the log, so it was not carried out.".into(),
            Refused::Moved => "It is not as the user saw it any more. Read it again and propose the change anew.".into(),
            Refused::Ambiguous { name, choices } => format!(
                "Several calendars or lists go by {name:?}: {}. Ask the user which one they mean and give it just as it stands here.",
                choices.join(", ")
            ),
            Refused::Shared => {
                "Others take part in this event and would be told of a change. The user changes it in Calendar.".into()
            }
            Refused::Declined => "The user said no. Do not try it again unless they ask for it.".into(),
            Refused::Senseless => "A title or text is missing or too long, or the end lies before the beginning.".into(),
            Refused::Away => "The program that reads the Mac's sources is not set up or does not answer. The user sets it up in the settings under Mac-Quellen.".into(),
            Refused::Failed { why } => format!("Reading failed: {why}"),
            Refused::Unknown => "It was refused for a reason this version does not know.".into(),
        }
    }
}

impl Explain for Refused {
    fn explain(&self) -> String {
        match self {
            Refused::Caller => t("Dieser Server darf die Quellen des Macs nicht lesen, weil macOS ihn nicht selbst gestartet hat. Starte ihn neu.").into(),
            Refused::Role => t("Das darf nur die Zentrale.").into(),
            Refused::Unswitched => t("Für Automationen der Zentrale ist das nicht eingeschaltet.").into(),
            Refused::Chat => t("Dieser Chat ist nicht freigegeben.").into(),
            Refused::Standing { source, standing } => match standing {
                Standing::Missing => tf("„{}“ hat auf diesem Mac keine Daten.", &[name(*source)]),
                Standing::Changed => tf(
                    "„{}“ speichert anders als erwartet. Bis {} angepasst ist, wird dort nichts gelesen.",
                    &[name(*source), ide_product::NAME],
                ),
                _ => tf("macOS erlaubt den Zugriff auf „{}“ nicht.", &[name(*source)]),
            },
            Refused::Layout { app, missing } => tf(
                "„{}“ speichert anders als erwartet ({} fehlt). Bis {} angepasst ist, wird dort nichts gelesen.",
                &[app_name(*app), missing, ide_product::NAME],
            ),
            Refused::NotKept => {
                t("Die Auswahl der Chats lässt sich auf diesem Mac nicht geschützt speichern. Deshalb wird keiner gelesen.")
                    .into()
            }
            Refused::NotLogged => t("Die Abfrage ließ sich nicht protokollieren und wurde deshalb nicht ausgeführt.").into(),
            Refused::Moved => t("Der Eintrag hat sich inzwischen geändert.").into(),
            Refused::Ambiguous { name, choices } => {
                tf("Mehrere Kalender oder Listen heißen „{}“: {}", &[name, &choices.join(", ")])
            }
            Refused::Shared => t("An diesem Termin nehmen andere teil. Ändere ihn im Kalender.").into(),
            Refused::Declined => t("Du hast abgelehnt.").into(),
            Refused::Senseless => t("Titel oder Text fehlen oder sind zu lang, oder das Ende liegt vor dem Beginn.").into(),
            Refused::Away => tf("„{}“ antwortet nicht.", &[ide_product::SOURCES_NAME]),
            Refused::Failed { why } => tf("Das Lesen ist fehlgeschlagen: {}", &[why]),
            Refused::Unknown => t("Das wurde aus einem Grund abgelehnt, den diese Version nicht kennt.").into(),
        }
    }
}

/// A change as the user is asked about it: every part with what it was and what it is to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub question: String,
    /// Nothing before stands for something new; what stays as it is comes too.
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub name: &'static str,
    pub before: Option<String>,
    pub after: String,
}

impl Card {
    /// The question about `change` over `basis`; `time` writes seconds since 1970 as the user reads them.
    pub fn of(change: &Change, basis: &Basis, time: &dyn Fn(i64) -> String) -> Card {
        let question = match change {
            Change::AddEvent { .. } => t("Termin anlegen?"),
            Change::ChangeEvent { .. } => t("Termin ändern?"),
            Change::AddReminder { .. } => t("Erinnerung anlegen?"),
            Change::ChangeReminder { .. } => t("Erinnerung ändern?"),
        };
        let after = match change {
            Change::AddEvent { event } | Change::ChangeEvent { event, .. } => event_parts(event, &basis.place, time),
            Change::AddReminder { reminder } | Change::ChangeReminder { reminder, .. } => {
                reminder_parts(reminder, &basis.place, time)
            }
        };
        let before = basis.before.as_ref().map(|before| match before {
            Thing::Event(event) => event_parts(&event.text, &event.kept_in, time),
            Thing::Reminder(reminder) => reminder_parts(&reminder.text, &reminder.kept_in, time),
        });
        let parts = after.into_iter().filter_map(|(name, after)| {
            let was = before
                .as_ref()
                .and_then(|before| before.iter().find(|(of, _)| *of == name));
            let was = was.map(|(_, was)| was.clone());
            let empty = after.is_empty() && was.as_deref().unwrap_or_default().is_empty();
            (!empty).then_some(Part {
                name,
                before: was,
                after,
            })
        });
        Card {
            question: question.to_owned(),
            parts: parts.collect(),
        }
    }

    /// The card as text, a line a part.
    pub fn text(&self) -> String {
        let line = |part: &Part| match &part.before {
            Some(before) if *before != part.after => format!("{}: {before} → {}", part.name, part.after),
            _ => format!("{}: {}", part.name, part.after),
        };
        self.parts.iter().map(line).collect::<Vec<_>>().join("\n")
    }
}

type Parts = Vec<(&'static str, String)>;

fn event_parts(event: &EventText, place: &Place, time: &dyn Fn(i64) -> String) -> Parts {
    let all_day = if event.all_day { t("Ja") } else { "" };
    vec![
        (t("Titel"), event.title.clone()),
        (t("Beginn"), time(event.begins)),
        (t("Ende"), time(event.ends)),
        (t("Ganztägig"), all_day.to_owned()),
        (t("Ort"), event.place.clone()),
        (t("Notizen"), event.notes.clone()),
        (t("Kalender"), place.label()),
    ]
}

fn reminder_parts(reminder: &ReminderText, place: &Place, time: &dyn Fn(i64) -> String) -> Parts {
    let done = if reminder.done { t("Ja") } else { "" };
    vec![
        (t("Titel"), reminder.title.clone()),
        (t("Fällig"), reminder.due.map(time).unwrap_or_default()),
        (t("Notizen"), reminder.notes.clone()),
        (t("Liste"), place.label()),
        (t("Erledigt"), done.to_owned()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::Event;

    #[test]
    fn a_server_macos_did_not_start_is_told_from_one_who_is_not_the_central_workspace() {
        assert_ne!(Refused::Caller.explain(), Refused::Role.explain());
        assert!(Refused::Caller.told().contains("restart"));
    }

    #[test]
    fn the_question_shows_every_part_as_it_was_and_as_it_is_to_be() {
        let was = EventText {
            title: "Zahnarzt".into(),
            begins: 1,
            ends: 2,
            place: "Hauptstr. 1".into(),
            ..EventText::default()
        };
        let event = EventText {
            ends: 3,
            place: String::new(),
            ..was.clone()
        };
        let before = Thing::Event(Event {
            id: "a".into(),
            text: was,
            kept_in: place("a", "iCloud"),
            shared: false,
        });
        let basis = Basis {
            before: Some(before),
            place: place("a", "iCloud"),
        };
        let change = Change::ChangeEvent { id: "a".into(), event };
        let time = |seconds| format!("um {seconds}");
        let text = Card::of(&change, &basis, &time).text();
        for part in [
            "Zahnarzt",
            "um 1",
            "um 2 → um 3",
            "Hauptstr. 1 → ",
            "Kalender: Familie (iCloud)",
        ] {
            assert!(text.contains(part), "{part} in {text}");
        }
        let moved = Basis {
            place: place("b", "Google"),
            ..basis
        };
        let text = Card::of(&change, &moved, &time).text();
        assert!(text.contains("Kalender: Familie (iCloud) → Familie (Google)"), "{text}");
    }

    fn place(id: &str, account: &str) -> Place {
        Place {
            id: id.into(),
            name: "Familie".into(),
            account: account.into(),
        }
    }

    #[test]
    fn a_new_reminder_names_the_list_it_goes_to_although_the_agent_did_not() {
        let change = Change::AddReminder {
            reminder: ReminderText {
                title: "Kuchen".into(),
                ..ReminderText::default()
            },
        };
        let basis = Basis {
            before: None,
            place: place("a", "iCloud"),
        };
        let text = Card::of(&change, &basis, &|_| String::new()).text();
        assert!(text.contains("Liste: Familie (iCloud)"), "{text}");
    }
}
