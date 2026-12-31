//! What stands in the column of the conversation, one below the other, without AppKit.

use ide_central::model::Written;
use ide_central::model::talk::Conversation;
use ide_central::wire::{DraftAttachment, SAID_FILES, Said, TalkEntry};
use splat_i18n::t;

/// What an item is, which stays as the conversation goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Key {
    /// The way to earlier entries.
    Earlier,
    /// The day of the entry with this id and those after it.
    Day(u64),
    Entry(u64),
    /// That the agent works.
    Works,
}

/// How an item reads; one that reads the same keeps its view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Reads {
    Always,
    Words(String),
    Entry { revision: u64, may_repeat: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Item {
    pub(super) key: Key,
    pub(super) reads: Reads,
}

/// The items of `talk`; `written` words a time as the user's locale does.
pub(super) fn items(talk: &Conversation, written: impl Fn(u64) -> Written) -> Vec<Item> {
    let mut items = Vec::new();
    if talk.earlier {
        items.push(Item {
            key: Key::Earlier,
            reads: Reads::Always,
        });
    }
    let last = talk.entries.last().map(|entry| entry.id);
    let mut day = None;
    for entry in &talk.entries {
        if !shows(entry) {
            continue;
        }
        let at = written(entry.at);
        if day.replace(at.days) != Some(at.days) {
            items.push(Item {
                key: Key::Day(entry.id),
                reads: Reads::Words(day_words(&at)),
            });
        }
        items.push(Item {
            key: Key::Entry(entry.id),
            reads: Reads::Entry {
                revision: entry.revision,
                may_repeat: !talk.works && last == Some(entry.id) && matches!(entry.said, Said::Notice { .. }),
            },
        });
    }
    if talk.thinks() {
        items.push(Item {
            key: Key::Works,
            reads: Reads::Always,
        });
    }
    items
}

/// Whether there is anything to see of `entry` yet.
fn shows(entry: &TalkEntry) -> bool {
    !matches!(&entry.said, Said::Agent { text, .. } if text.is_empty())
}

fn day_words(at: &Written) -> String {
    match at.days {
        0 => t("Heute").to_owned(),
        -1 => t("Gestern").to_owned(),
        _ => at.day.clone(),
    }
}

/// What the user said last, which a notice after it is about: its entry, the text and the files.
pub(super) fn last_said(talk: &Conversation) -> Option<(u64, String, Vec<DraftAttachment>)> {
    talk.entries.iter().rev().find_map(|entry| match &entry.said {
        Said::User { text, files, .. } => Some((entry.id, text.clone(), files.clone())),
        _ => None,
    })
}

/// The tag of the button that opens the file at `place` of the entry `entry`.
pub(super) fn file_tag(entry: u64, place: usize) -> isize {
    let tag = usize::try_from(entry)
        .ok()
        .and_then(|entry| entry.checked_mul(SAID_FILES)?.checked_add(place));
    tag.and_then(|tag| isize::try_from(tag).ok()).unwrap_or(-1)
}

/// The entry and the id of the file a button with `tag` opens.
pub(super) fn file_at(talk: &Conversation, tag: isize) -> Option<(u64, String)> {
    let tag = usize::try_from(tag).ok()?;
    let entry = (tag / SAID_FILES) as u64;
    let said = talk.entries.iter().find(|held| held.id == entry)?;
    match &said.said {
        Said::User { files, .. } => Some((entry, files.get(tag % SAID_FILES)?.id.clone())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86_400;

    fn written(at: u64) -> Written {
        Written {
            days: (at / DAY).cast_signed() - 10,
            time: String::new(),
            date: String::new(),
            day: format!("day {}", at / DAY),
        }
    }

    fn entry(id: u64, day: u64, said: Said) -> TalkEntry {
        TalkEntry {
            id,
            at: day * DAY,
            revision: id,
            said,
        }
    }

    fn user(text: &str) -> Said {
        Said::User {
            text: text.into(),
            project: None,
            spoken: false,
            files: Vec::new(),
        }
    }

    fn keys(talk: &Conversation) -> Vec<Key> {
        items(talk, written).into_iter().map(|item| item.key).collect()
    }

    #[test]
    fn each_day_begins_with_its_name() {
        let talk = Conversation {
            entries: vec![
                entry(1, 3, user("a")),
                entry(2, 9, user("b")),
                entry(3, 10, user("c")),
                entry(4, 10, user("d")),
            ],
            earlier: true,
            ..Conversation::default()
        };
        let words: Vec<_> = (items(&talk, written).into_iter())
            .filter_map(|item| match item.reads {
                Reads::Words(words) => Some(words),
                _ => None,
            })
            .collect();
        assert_eq!(words, ["day 3", t("Gestern"), t("Heute")]);
        assert_eq!(keys(&talk).first(), Some(&Key::Earlier));
        assert_eq!(keys(&talk).len(), 8);
        assert_eq!(last_said(&talk), Some((4, "d".to_owned(), Vec::new())));
    }

    #[test]
    fn a_button_leads_to_the_file_of_its_entry() {
        let file = |id: usize| DraftAttachment {
            id: id.to_string(),
            name: "a.txt".into(),
            size: 1,
        };
        let said = |files: std::ops::Range<usize>| Said::User {
            text: String::new(),
            project: None,
            spoken: false,
            files: files.map(file).collect(),
        };
        let talk = Conversation {
            entries: vec![entry(3, 10, said(0..SAID_FILES)), entry(4, 10, said(50..51))],
            ..Conversation::default()
        };
        let opens = |entry, place| file_at(&talk, file_tag(entry, place));
        assert_eq!(opens(3, 0), Some((3, "0".into())));
        assert_eq!(opens(3, SAID_FILES - 1), Some((3, (SAID_FILES - 1).to_string())));
        assert_eq!(opens(4, 0), Some((4, "50".into())));
        assert_eq!((opens(4, 1), opens(5, 0)), (None, None));
        assert_eq!(file_at(&talk, file_tag(u64::MAX, 0)), None);
        assert_eq!(last_said(&talk), Some((4, String::new(), vec![file(50)])));
    }

    #[test]
    fn an_answer_without_words_is_the_agent_at_work() {
        let answer = |text: &str| Said::Agent {
            text: text.into(),
            agent: "Claude".into(),
            writes: true,
        };
        let mut talk = Conversation {
            entries: vec![entry(1, 10, user("a")), entry(2, 10, answer(""))],
            works: true,
            ..Conversation::default()
        };
        assert_eq!(keys(&talk), [Key::Day(1), Key::Entry(1), Key::Works]);
        talk.entries[1] = entry(2, 10, answer("Hello"));
        assert_eq!(keys(&talk), [Key::Day(1), Key::Entry(1), Key::Entry(2)]);
    }

    #[test]
    fn only_the_notice_at_the_end_offers_to_send_again() {
        let notice = || Said::Notice { text: "full".into() };
        let talk = Conversation {
            entries: vec![entry(1, 10, notice()), entry(2, 10, user("a")), entry(3, 10, notice())],
            ..Conversation::default()
        };
        let offers = |talk: &Conversation| -> Vec<bool> {
            let reads = items(talk, written).into_iter().map(|item| item.reads);
            reads
                .map(|reads| matches!(reads, Reads::Entry { may_repeat: true, .. }))
                .collect()
        };
        assert_eq!(offers(&talk), [false, false, false, true]);
        let works = Conversation { works: true, ..talk };
        assert!(!offers(&works).contains(&true));
    }
}
