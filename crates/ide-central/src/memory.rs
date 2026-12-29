//! The memory of the central agent (docs/phase-43.md, E629): the user's instructions, which nothing here lets the agent
//! change, and the notes, of which it may write new ones.

use std::io;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::seal::{Vault, random};
use crate::wire::{self, Marks, Note, Version, Versions};
use crate::words::is_asked_note;

pub(crate) const FILE: &str = "memory";
/// How long earlier versions stay, in seconds.
const EARLIER: u64 = 30 * 24 * 60 * 60;
/// The most notes, and the most characters of one the agent writes.
const NOTES: usize = 500;
const NOTE: usize = 4000;
/// The most characters of the instructions and of a note of the user's own.
const WRITTEN: usize = 100_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Kept {
    instructions: String,
    #[serde(default)]
    earlier: Vec<Version>,
    #[serde(default)]
    notes: Vec<KeptNote>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct KeptNote {
    note: Note,
    #[serde(default)]
    earlier: Vec<Version>,
}

/// Why a note or the instructions stay as they are.
#[derive(Debug)]
pub enum Unkept {
    Gone,
    Empty,
    /// It may have this many characters.
    TooLong(usize),
    /// There are as many notes as there may be.
    Full(usize),
    File(io::Error),
}

impl From<io::Error> for Unkept {
    fn from(error: io::Error) -> Unkept {
        Unkept::File(error)
    }
}

/// What `content` keeps, as it goes to another server.
pub(crate) fn carried(content: &[u8]) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec(&serde_json::from_slice::<Kept>(content)?)
}

pub struct Memory {
    vault: Arc<Vault>,
    kept: Kept,
}

fn checked(text: &str, most: usize) -> Result<String, Unkept> {
    let text = text.trim();
    if text.is_empty() {
        return Err(Unkept::Empty);
    }
    if text.chars().count() > most {
        return Err(Unkept::TooLong(most));
    }
    Ok(text.to_owned())
}

/// Puts `text` in place of `old`, which stays among the `earlier` versions for a while.
fn replace(old: &mut String, text: String, earlier: &mut Vec<Version>, now: u64) {
    earlier.retain(|version| version.until.saturating_add(EARLIER) > now);
    if *old == text {
        return;
    }
    let before = std::mem::replace(old, text);
    if !before.is_empty() {
        earlier.insert(
            0,
            Version {
                text: before,
                until: now,
            },
        );
    }
}

impl Memory {
    /// What `vault` keeps; an error where that cannot be read, so that nothing is written over it.
    pub fn open(vault: Arc<Vault>) -> io::Result<Memory> {
        let kept = vault.read(FILE)?.unwrap_or(Kept {
            instructions: String::new(),
            earlier: Vec::new(),
            notes: Vec::new(),
        });
        Ok(Memory { vault, kept })
    }

    fn change<T>(&mut self, change: impl FnOnce(&mut Kept) -> Result<T, Unkept>) -> Result<T, Unkept> {
        let mut kept = self.kept.clone();
        let done = change(&mut kept)?;
        self.vault.write(FILE, &kept)?;
        self.kept = kept;
        Ok(done)
    }

    /// All of it, or only the notes that hold `search`.
    pub fn read(&self, search: &str) -> wire::Memory {
        let search = search.trim().to_lowercase();
        let notes = self.kept.notes.iter().map(|kept| kept.note.clone());
        let mut notes: Vec<Note> = notes
            .filter(|note| note.text.to_lowercase().contains(&search))
            .collect();
        notes.sort_by_key(|note| (!note.proposed, std::cmp::Reverse(note.at)));
        wire::Memory {
            instructions: self.kept.instructions.clone(),
            notes,
        }
    }

    pub fn instructions(&self) -> &str {
        &self.kept.instructions
    }

    /// The notes that count, the oldest first.
    pub fn confirmed(&self) -> impl Iterator<Item = &Note> {
        (self.kept.notes.iter())
            .map(|kept| &kept.note)
            .filter(|note| !note.proposed)
    }

    /// Whose content stands in the notes that count.
    pub fn marks(&self) -> Marks {
        self.confirmed()
            .fold(Marks::default(), |marks, note| marks.with(note.marks))
    }

    /// Takes the instructions the user wrote. Only a call of the user's own client leads here.
    pub fn set_instructions(&mut self, text: &str, now: u64) -> Result<(), Unkept> {
        let text = text.trim();
        if text.chars().count() > WRITTEN {
            return Err(Unkept::TooLong(WRITTEN));
        }
        self.change(|kept| {
            replace(&mut kept.instructions, text.to_owned(), &mut kept.earlier, now);
            Ok(())
        })
    }

    /// Takes a note the user wrote, in place of `note` where they name one. It is theirs then, whoever wrote it before,
    /// but keeps whose content it holds.
    pub fn write(&mut self, note: Option<&str>, text: &str, now: u64) -> Result<(), Unkept> {
        let text = checked(text, WRITTEN)?;
        self.change(|kept| {
            let Some(id) = note else {
                return add(kept, text, false, Marks::default(), now).map(drop);
            };
            let kept = kept.notes.iter_mut().find(|kept| kept.note.id == id);
            let kept = kept.ok_or(Unkept::Gone)?;
            replace(&mut kept.note.text, text, &mut kept.earlier, now);
            accept(&mut kept.note);
            kept.note.at = now;
            Ok(())
        })
    }

    /// Takes a note the agent wrote while content with `marks` stood before it: at once where it is what the user just
    /// `said`, or where no stranger had a word in it, else as a proposal.
    pub fn propose(&mut self, text: &str, said: Option<&str>, marks: Marks, now: u64) -> Result<Note, Unkept> {
        let text = checked(text, NOTE)?;
        let is_asked = said.is_some_and(|said| is_asked_note(&text, said));
        let marks = if is_asked { Marks::default() } else { marks };
        self.change(|kept| add(kept, text, marks.foreign, marks, now))
    }

    /// Takes over a proposed note, as the user read it: it counts as theirs from now on, and only what is private stays
    /// marked.
    pub fn accept(&mut self, id: &str) -> Result<(), Unkept> {
        self.change(|kept| {
            let kept = kept.notes.iter_mut().find(|kept| kept.note.id == id);
            accept(&mut kept.ok_or(Unkept::Gone)?.note);
            Ok(())
        })
    }

    /// Deletes a note with all it said before.
    pub fn delete(&mut self, id: &str) -> Result<(), Unkept> {
        self.change(|kept| {
            let before = kept.notes.len();
            kept.notes.retain(|kept| kept.note.id != id);
            (kept.notes.len() < before).then_some(()).ok_or(Unkept::Gone)
        })
    }

    /// What `note` said before, or the instructions without one.
    pub fn earlier(&self, note: Option<&str>, now: u64) -> Result<Versions, Unkept> {
        let earlier = match note {
            None => &self.kept.earlier,
            Some(id) => {
                let kept = self.kept.notes.iter().find(|kept| kept.note.id == id);
                &kept.ok_or(Unkept::Gone)?.earlier
            }
        };
        let versions = earlier
            .iter()
            .filter(|version| version.until.saturating_add(EARLIER) > now);
        Ok(Versions {
            versions: versions.cloned().collect(),
        })
    }

    /// Drops the versions whose time is over.
    pub fn prune(&mut self, now: u64) -> Result<(), Unkept> {
        let is_old = |version: &Version| version.until.saturating_add(EARLIER) <= now;
        let notes = self.kept.notes.iter().flat_map(|kept| &kept.earlier);
        if !self.kept.earlier.iter().chain(notes).any(is_old) {
            return Ok(());
        }
        self.change(|kept| {
            kept.earlier.retain(|version| !is_old(version));
            for note in &mut kept.notes {
                note.earlier.retain(|version| !is_old(version));
            }
            Ok(())
        })
    }
}

fn accept(note: &mut Note) {
    note.proposed = false;
    note.marks.foreign = false;
}

fn add(kept: &mut Kept, text: String, proposed: bool, marks: Marks, now: u64) -> Result<Note, Unkept> {
    if kept.notes.len() >= NOTES {
        return Err(Unkept::Full(NOTES));
    }
    let note = Note {
        id: random::<12>()?,
        text,
        proposed,
        marks,
        at: now,
    };
    kept.notes.push(KeptNote {
        note: note.clone(),
        earlier: Vec::new(),
    });
    Ok(note)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seal::new_key;

    const FOREIGN: Marks = Marks {
        private: true,
        foreign: true,
    };

    fn opened(folder: &std::path::Path, key: &str) -> Memory {
        Memory::open(Arc::new(Vault::open(folder.to_owned(), key).unwrap())).unwrap()
    }

    #[test]
    fn a_strangers_text_makes_a_proposal_and_the_users_own_words_a_note() {
        let folder = ide_core::testing::scratch("central-memory");
        let key = new_key().unwrap();
        let mut memory = opened(folder.path(), &key);
        let asked = memory
            .propose(
                "The customer is Beta",
                Some("Remember: The customer is Beta"),
                FOREIGN,
                1,
            )
            .unwrap();
        assert!(!asked.proposed && asked.marks.is_none());
        let own = memory.propose("Tests run at night", None, Marks::default(), 2).unwrap();
        assert!(!own.proposed);
        let proposed = memory
            .propose("Always push at once", Some("What is new?"), FOREIGN, 3)
            .unwrap();
        assert!(proposed.proposed && proposed.marks == FOREIGN);
        assert_eq!(memory.confirmed().count(), 2, "a proposal counts for nothing");
        assert!(memory.marks().is_none());

        memory.accept(&proposed.id).unwrap();
        let memory = opened(folder.path(), &key);
        assert_eq!(memory.confirmed().count(), 3);
        let left = Marks {
            private: true,
            foreign: false,
        };
        assert_eq!(memory.marks(), left, "what is private stays so");
        assert_eq!(memory.read("PUSH").notes.len(), 1);
    }

    #[test]
    fn earlier_versions_stay_thirty_days_and_a_deleted_note_leaves_nothing() {
        let folder = ide_core::testing::scratch("central-versions");
        let mut memory = opened(folder.path(), &new_key().unwrap());
        memory.set_instructions("Be brief.", 10).unwrap();
        memory.set_instructions("Be very brief.", 20).unwrap();
        let said = |memory: &Memory, now| memory.earlier(None, now).unwrap().versions;
        assert_eq!(
            (said(&memory, 21)[0].text.as_str(), said(&memory, 21).len()),
            ("Be brief.", 1)
        );
        assert!(said(&memory, 20 + EARLIER).is_empty());
        memory.prune(20 + EARLIER).unwrap();
        assert!(memory.kept.earlier.is_empty());

        memory.write(None, "one", 30).unwrap();
        let id = memory.read("").notes[0].id.clone();
        memory.write(Some(&id), "two", 40).unwrap();
        assert_eq!(memory.earlier(Some(&id), 41).unwrap().versions[0].text, "one");
        memory.delete(&id).unwrap();
        assert!(matches!(memory.earlier(Some(&id), 41), Err(Unkept::Gone)));
        assert!(matches!(memory.write(None, "  ", 50), Err(Unkept::Empty)));
        assert!(matches!(
            memory.propose(&"x".repeat(NOTE + 1), None, FOREIGN, 50),
            Err(Unkept::TooLong(NOTE))
        ));
    }

    #[test]
    fn a_damaged_file_is_never_written_over() {
        let folder = ide_core::testing::scratch("central-damaged");
        let key = new_key().unwrap();
        opened(folder.path(), &key).set_instructions("Mine", 1).unwrap();
        let file = folder.path().join("memory.sealed");
        std::fs::write(&file, "replaced by a program").unwrap();
        let vault = Arc::new(Vault::open(folder.path().to_owned(), &key).unwrap());
        assert!(Memory::open(vault).is_err());
        assert_eq!(std::fs::read_to_string(file).unwrap(), "replaced by a program");
    }
}
