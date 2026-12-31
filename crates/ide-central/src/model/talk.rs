//! The conversation as a client keeps it between two answers of the server, and what stands around it.

use splat_i18n::{t, tf};

use crate::wire::{Card, Entries, Marks, Operator, Said, Talk, TalkEntry};

/// All of the conversation a client has read so far, the oldest entry first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Conversation {
    pub revision: u64,
    pub entries: Vec<TalkEntry>,
    /// Whether the server has more before the first entry.
    pub earlier: bool,
    /// Whether the agent works now.
    pub works: bool,
    /// Who answers; none until the user chose.
    pub operator: Option<Operator>,
    pub marks: Marks,
    /// Whether files can go with what the user says.
    pub takes_files: bool,
}

impl Conversation {
    /// Takes an answer of the server. Answers may overtake each other, so an older one changes nothing newer.
    pub fn take(&mut self, talk: Talk) {
        let is_newer = talk.revision >= self.revision;
        if talk.whole {
            if !is_newer {
                return;
            }
            self.replace(talk.entries, talk.earlier);
        } else {
            for entry in talk.entries {
                self.put(entry);
            }
        }
        if is_newer {
            self.revision = talk.revision;
            self.works = talk.works;
            self.operator = talk.operator;
            self.marks = talk.marks;
            self.takes_files = talk.takes_files;
        }
    }

    /// Makes `entries` the end of the conversation; what was read of the time before them stays where it joins them.
    fn replace(&mut self, entries: Vec<TalkEntry>, earlier: bool) {
        let first = entries.first().map(|entry| entry.id);
        let joins = earlier && first.is_some_and(|first| self.entries.last().is_some_and(|last| last.id >= first));
        match first.filter(|_| joins) {
            Some(first) => self.entries.retain(|entry| entry.id < first),
            None => self.entries.clear(),
        }
        if self.entries.is_empty() {
            self.earlier = earlier;
        }
        self.entries.extend(entries);
    }

    fn put(&mut self, entry: TalkEntry) {
        match self.entries.binary_search_by_key(&entry.id, |old| old.id) {
            Ok(at) => {
                if let Some(old) = self.entries.get_mut(at).filter(|old| old.revision <= entry.revision) {
                    *old = entry;
                }
            }
            Err(at) => self.entries.insert(at, entry),
        }
    }

    /// The id of the oldest entry while the server has earlier ones.
    pub fn before(&self) -> Option<u64> {
        self.entries.first().filter(|_| self.earlier).map(|entry| entry.id)
    }

    /// Takes the entries `found` right before the entry `before`, unless the conversation begins elsewhere by now.
    pub fn take_earlier(&mut self, before: u64, found: Entries) {
        if self.before() != Some(before) {
            return;
        }
        let mut entries = found.entries;
        entries.retain(|entry| entry.id < before);
        entries.append(&mut self.entries);
        self.entries = entries;
        self.earlier = found.earlier;
    }

    /// The card that is the entry `id`.
    pub fn card(&self, id: u64) -> Option<&Card> {
        let entry = self.entries.iter().find(|entry| entry.id == id)?;
        match &entry.said {
            Said::Card(card) => Some(card),
            _ => None,
        }
    }

    /// What the agent is at while nothing of its answer shows yet; none while it rests or writes.
    pub fn thinks(&self) -> bool {
        let writes =
            |entry: &TalkEntry| matches!(&entry.said, Said::Agent { writes: true, text, .. } if !text.is_empty());
        self.works && !self.entries.last().is_some_and(writes)
    }
}

/// What the tab of the conversation shows below or in place of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stage {
    /// Nothing was read yet.
    Reads,
    /// The server is away; what it said last stays.
    Away,
    /// It keeps no central workspace the user can talk to, for this reason.
    Refuses(String),
    /// Nobody was chosen to answer yet.
    SetUp,
    Talks,
}

impl Stage {
    pub fn of(talk: Option<&Conversation>, is_away: bool, refuses: Option<String>) -> Stage {
        match (refuses, talk) {
            (Some(why), _) => Stage::Refuses(why),
            _ if is_away => Stage::Away,
            (None, None) => Stage::Reads,
            (None, Some(talk)) if talk.operator.is_none() => Stage::SetUp,
            _ => Stage::Talks,
        }
    }
}

/// One line of small print under what the agent wrote: whose content stands behind it; none for nobody else's.
pub fn marked(marks: Marks) -> Option<&'static str> {
    match (marks.private, marks.foreign) {
        (true, true) => Some(t("Beruht auf privaten Inhalten und auf Texten von Dritten.")),
        (true, false) => Some(t("Beruht auf privaten Inhalten.")),
        (false, true) => Some(t("Beruht auf Texten von Dritten.")),
        (false, false) => None,
    }
}

/// How an entry that is one line of its own reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remark {
    /// The name of an SF Symbol.
    pub symbol: &'static str,
    pub text: String,
    pub fails: bool,
}

/// `said` as a remark; none for what is shown in another shape.
pub fn remark(said: &Said) -> Option<Remark> {
    let (symbol, text, fails) = match said {
        Said::Step { text, failed: true } => ("exclamationmark.triangle", text.clone(), true),
        Said::Step { text, failed: false } => ("eye", text.clone(), false),
        Said::Noted { text, proposed, .. } => {
            let words = if *proposed {
                tf("Notiz vorgeschlagen: {}", &[text])
            } else {
                tf("Gemerkt: {}", &[text])
            };
            ("note.text", words, false)
        }
        Said::Anew { .. } => (
            "arrow.triangle.2.circlepath",
            t("Neuer Abschnitt. Die Zentrale arbeitet mit einer kurzen Zusammenfassung weiter.").to_owned(),
            false,
        ),
        Said::Drafted { title, .. } => ("square.and.pencil", tf("Entwurf: {}", &[title]), false),
        Said::Barred { text, .. } => ("lock", text.clone(), false),
        Said::Notice { text } => ("info.circle", text.clone(), false),
        Said::Unknown => (
            "questionmark.square.dashed",
            t("Dieser Eintrag braucht eine neuere Version der App.").to_owned(),
            false,
        ),
        Said::User { .. } | Said::Agent { .. } | Said::Card(_) | Said::Task(_) | Said::Found { .. } => return None,
    };
    Some(Remark { symbol, text, fails })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: u64, revision: u64, text: &str) -> TalkEntry {
        TalkEntry {
            id,
            at: id,
            revision,
            said: Said::Agent {
                text: text.into(),
                agent: "Claude".into(),
                writes: false,
            },
        }
    }

    fn talk(revision: u64, whole: bool, entries: Vec<TalkEntry>) -> Talk {
        Talk {
            revision,
            whole,
            entries,
            ..Talk::default()
        }
    }

    fn ids(of: &Conversation) -> Vec<u64> {
        of.entries.iter().map(|entry| entry.id).collect()
    }

    #[test]
    fn a_change_replaces_its_entry_and_a_new_one_follows() {
        let mut held = Conversation::default();
        held.take(talk(2, true, vec![entry(1, 1, "a"), entry(2, 2, "b")]));
        held.take(talk(4, false, vec![entry(2, 3, "bb"), entry(3, 4, "c")]));
        assert_eq!((ids(&held), held.revision), (vec![1, 2, 3], 4));
        assert_eq!(held.entries[1], entry(2, 3, "bb"));
    }

    #[test]
    fn an_answer_that_was_overtaken_changes_nothing_newer() {
        let mut held = Conversation::default();
        held.take(Talk {
            works: true,
            ..talk(5, true, vec![entry(1, 5, "new")])
        });
        held.take(talk(3, true, vec![entry(1, 3, "old")]));
        held.take(talk(3, false, vec![entry(1, 3, "old")]));
        assert_eq!((held.entries[0].clone(), held.works), (entry(1, 5, "new"), true));
    }

    #[test]
    fn earlier_entries_stay_when_the_latest_ones_are_read_anew() {
        let mut held = Conversation::default();
        let latest = |revision| Talk {
            earlier: true,
            ..talk(revision, true, vec![entry(5, 1, "e"), entry(6, 1, "f")])
        };
        held.take(latest(1));
        assert_eq!(held.before(), Some(5));
        let found = Entries {
            entries: vec![entry(3, 1, "c"), entry(4, 1, "d")],
            earlier: false,
        };
        held.take_earlier(5, found.clone());
        assert_eq!((ids(&held), held.before()), (vec![3, 4, 5, 6], None));
        held.take(latest(2));
        assert_eq!((ids(&held), held.earlier), (vec![3, 4, 5, 6], false));
        held.take_earlier(5, found);
        assert_eq!(ids(&held), [3, 4, 5, 6], "it was read already");
    }

    #[test]
    fn a_cleared_conversation_and_one_with_a_gap_begin_anew() {
        let mut held = Conversation::default();
        held.take(talk(1, true, vec![entry(1, 1, "a")]));
        let far = Talk {
            earlier: true,
            ..talk(2, true, vec![entry(90, 2, "z")])
        };
        held.take(far);
        assert_eq!((ids(&held), held.before()), (vec![90], Some(90)));
        held.take(talk(3, true, Vec::new()));
        assert_eq!((ids(&held), held.earlier), (Vec::new(), false));
    }

    #[test]
    fn it_thinks_until_something_of_the_answer_shows() {
        let mut held = Conversation {
            works: true,
            ..Conversation::default()
        };
        assert!(held.thinks());
        let mut writing = entry(1, 1, "");
        for (words, thinks) in [("", true), ("Hello", false)] {
            if let Said::Agent { text, writes, .. } = &mut writing.said {
                *writes = true;
                words.clone_into(text);
            }
            held.entries = vec![writing.clone()];
            assert_eq!(held.thinks(), thinks);
        }
        held.works = false;
        assert!(!held.thinks());
    }

    #[test]
    fn the_tab_says_what_is_missing_first() {
        let bare = Conversation::default();
        let set_up = Conversation {
            operator: Some(Operator::default()),
            ..Conversation::default()
        };
        assert_eq!(Stage::of(None, false, None), Stage::Reads);
        assert_eq!(Stage::of(Some(&bare), false, None), Stage::SetUp);
        assert_eq!(Stage::of(Some(&set_up), false, None), Stage::Talks);
        assert_eq!(Stage::of(Some(&bare), true, None), Stage::Away);
        assert_eq!(
            Stage::of(Some(&set_up), false, Some("old".into())),
            Stage::Refuses("old".into())
        );
    }

    #[test]
    fn a_step_that_failed_and_a_proposal_say_so() {
        let step = remark(&Said::Step {
            text: "x".into(),
            failed: true,
        });
        assert!(step.is_some_and(|step| step.fails));
        let noted = |proposed| {
            remark(&Said::Noted {
                note: "n".into(),
                text: "tea".into(),
                proposed,
            })
        };
        assert_ne!(noted(true), noted(false));
        assert_eq!(remark(&entry(1, 1, "a").said), None);
    }
}
