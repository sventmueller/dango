//! What the central agent remembers and what a search of the conversation finds, as the user reads them.

use splat_i18n::{t, tf};

use crate::wire::{CardAsk, Marks, Note, Said, TalkEntry};

/// What the user looks at or changes: the instructions, a note by its id, or one still to be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    Instructions,
    Note(String),
    New,
}

/// The line below `note`, which was written on the day `day`.
pub fn origin(note: &Note, day: &str) -> String {
    let whose = match note.marks {
        Marks { foreign: true, .. } => Some(t("enthält Texte von Dritten")),
        Marks { private: true, .. } => Some(t("enthält private Inhalte")),
        Marks { .. } => None,
    };
    [Some(day), whose].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// An entry a search found: who said it, and the part of it around the words sought.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub who: String,
    pub text: String,
}

/// How much of a text stands before the words sought, and how much there is at the most, in characters.
const BEFORE: usize = 60;
const MOST: usize = 240;

impl Found {
    pub fn of(entry: &TalkEntry, sought: &str) -> Option<Found> {
        let said;
        let (who, text) = match &entry.said {
            Said::User { text, files, .. } => {
                let names = files.iter().map(|file| file.name.as_str());
                said = std::iter::once(text.as_str())
                    .chain(names)
                    .collect::<Vec<_>>()
                    .join(" ");
                (t("Du").to_owned(), &said)
            }
            Said::Agent { text, agent, .. } => (agent.clone(), text),
            Said::Card(card) => match &card.ask {
                CardAsk::Work { text, agent_name, .. } => (tf("Karte für {}", &[agent_name]), text),
                CardAsk::Search {
                    arguments, connection, ..
                } => (tf("Suche in {}", &[connection]), arguments),
                CardAsk::Calendar { question, text, .. } => (question.clone(), text),
                CardAsk::Unknown => return None,
            },
            Said::Task(task) => (tf("Auftrag in {}", &[&task.project.name]), &task.text),
            Said::Noted { text, .. } => (t("Notiz").to_owned(), text),
            Said::Found { connection, text, .. } => (tf("Ergebnis aus {}", &[connection]), text),
            Said::Drafted { title, .. } => (t("Entwurf").to_owned(), title),
            Said::Anew { summary } => (t("Zusammenfassung").to_owned(), summary),
            Said::Step { text, .. } | Said::Notice { text } | Said::Barred { text, .. } => {
                (t("Zentrale").to_owned(), text)
            }
            Said::Unknown => return None,
        };
        Some(Found {
            who,
            text: around(text, sought),
        })
    }
}

/// The part of `text` around the first place that reads `sought`, on one line.
fn around(text: &str, sought: &str) -> String {
    let line: Vec<char> = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().collect();
    let lower = |c: &char| c.to_lowercase().next().unwrap_or(*c);
    let sought: Vec<char> = sought.trim().chars().map(|c| lower(&c)).collect();
    let at = (!sought.is_empty())
        .then(|| {
            line.windows(sought.len())
                .position(|part| part.iter().map(lower).eq(sought.iter().copied()))
        })
        .flatten()
        .unwrap_or(0);
    let start = at.saturating_sub(BEFORE);
    let end = line.len().min(start + MOST);
    let part: String = line.get(start..end).unwrap_or_default().iter().collect();
    let (before, after) = (
        if start > 0 { "…" } else { "" },
        if end < line.len() { "…" } else { "" },
    );
    format!("{before}{}{after}", part.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_shows_the_part_around_the_words() {
        let text = format!(
            "{} Der Rechnungslauf\nist fertig. {}",
            "vorher ".repeat(40),
            "nachher ".repeat(60)
        );
        let shown = around(&text, "rechnungsLAUF ist");
        assert!(shown.starts_with('…') && shown.ends_with('…'), "{shown}");
        assert!(shown.contains("Der Rechnungslauf ist fertig."), "{shown}");
        assert!(shown.chars().count() <= MOST + 2);
    }

    #[test]
    fn a_short_text_shows_whole_wherever_the_words_stand() {
        assert_eq!(around("Alles ist gut", "gut"), "Alles ist gut");
        assert_eq!(around("Alles ist gut", "anderes"), "Alles ist gut");
        assert_eq!(around("", ""), "");
    }

    #[test]
    fn the_line_of_a_note_says_whose_content_it_holds() {
        let note = |private, foreign| Note {
            id: "n".into(),
            text: "x".into(),
            proposed: false,
            marks: Marks { private, foreign },
            at: 0,
        };
        assert_eq!(origin(&note(false, false), "Heute"), "Heute");
        assert_eq!(origin(&note(true, false), "Heute"), "Heute · enthält private Inhalte");
        assert_eq!(origin(&note(true, true), "Heute"), "Heute · enthält Texte von Dritten");
    }

    #[test]
    fn what_was_said_is_found_with_who_said_it() {
        let entry = |said| TalkEntry {
            id: 1,
            at: 0,
            revision: 1,
            said,
        };
        let said = entry(Said::Agent {
            text: "Zwei Tests laufen".into(),
            agent: "Claude".into(),
            writes: false,
        });
        let found = Found::of(&said, "tests").expect("an answer is found");
        assert_eq!(
            (found.who.as_str(), found.text.as_str()),
            ("Claude", "Zwei Tests laufen")
        );
        assert_eq!(Found::of(&entry(Said::Unknown), "x"), None);
    }
}
