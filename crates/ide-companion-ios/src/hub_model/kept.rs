//! What the iPhone holds of a central workspace, and the part of it that stays on the device for a launch without the
//! Mac: what waits and the end of the conversation, whose whole stays on the server.

use std::path::{Path, PathBuf};

use ide_central::wire::{CentralOverview, Entries, Marks, Talk, TalkEntry};
use serde::{Deserialize, Serialize};

/// How many of the latest entries stay on the device.
pub(crate) const KEPT: usize = 40;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Held {
    /// The prefix of its server's ids, and the name the user knows the server by.
    pub(crate) prefix: String,
    pub(crate) name: String,
    /// When the server last answered, in milliseconds since 1970.
    pub(crate) read: f64,
    pub(crate) overview: CentralOverview,
    /// That of the conversation.
    pub(crate) revision: u64,
    /// Without a gap, the oldest first.
    pub(crate) entries: Vec<TalkEntry>,
    /// The server has more before the first.
    pub(crate) earlier: bool,
    /// The agent works now.
    #[serde(skip)]
    pub(crate) works: bool,
    /// Whose content the agent has before it now.
    #[serde(skip)]
    pub(crate) marks: Marks,
    /// The server takes what the user says by speech.
    #[serde(skip)]
    pub(crate) takes_speech: bool,
    /// It takes files with what the user says, and tells of what ran by itself.
    #[serde(skip)]
    pub(crate) takes_files: bool,
}

impl Held {
    pub(crate) fn new((prefix, name): (String, String), overview: CentralOverview, talk: Talk, now: f64) -> Held {
        Held {
            prefix,
            name,
            read: now,
            overview,
            revision: talk.revision,
            entries: talk.entries,
            earlier: talk.earlier,
            works: talk.works,
            marks: talk.marks,
            takes_speech: talk.takes_speech,
            takes_files: talk.takes_files,
        }
    }

    /// Takes in what `talk` says anew.
    pub(crate) fn take(&mut self, talk: Talk) {
        self.revision = talk.revision;
        self.works = talk.works;
        self.marks = talk.marks;
        self.takes_speech = talk.takes_speech;
        self.takes_files = talk.takes_files;
        if talk.whole {
            self.take_whole(talk.entries, talk.earlier);
            return;
        }
        for entry in talk.entries {
            match self.entries.binary_search_by_key(&entry.id, |known| known.id) {
                Ok(at) => self.entries[at] = entry,
                // One from before what is held would stand there without those between.
                Err(0) if self.earlier && !self.entries.is_empty() => {}
                Err(at) => self.entries.insert(at, entry),
            }
        }
    }

    /// Takes `entries` for the latest there are, behind the earlier ones held where they follow on them.
    fn take_whole(&mut self, entries: Vec<TalkEntry>, earlier: bool) {
        let first = entries.first().map_or(0, |entry| entry.id);
        let meets = self.entries.iter().any(|known| known.id == first);
        if earlier && meets {
            self.entries.retain(|known| known.id < first);
        } else {
            self.entries.clear();
            self.earlier = earlier;
        }
        self.entries.extend(entries);
    }

    /// Puts what the server `found` before the entry `before` in front of it.
    pub(crate) fn put_before(&mut self, before: u64, found: Entries) {
        if self.entries.first().is_none_or(|first| first.id != before) {
            return;
        }
        self.earlier = found.earlier;
        let older = found.entries.into_iter().filter(|entry| entry.id < before);
        self.entries.splice(0..0, older);
    }

    pub(crate) fn entry(&self, id: u64) -> Option<&TalkEntry> {
        let at = self.entries.binary_search_by_key(&id, |known| known.id).ok()?;
        self.entries.get(at)
    }

    /// What of it stays on the device.
    pub(crate) fn to_keep(&self) -> Held {
        let surplus = self.entries.len().saturating_sub(KEPT);
        Held {
            entries: self.entries[surplus..].to_vec(),
            earlier: self.earlier || surplus > 0,
            ..self.clone()
        }
    }
}

/// Where it stays, with the app's data.
pub(crate) fn path() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    Some(home.join("Library/Application Support/hub.json"))
}

/// What `path` holds: nothing where it is missing or damaged, as the server has all of it, and an error where it
/// could not be read, as while the iPhone is locked.
pub(crate) fn read(path: &Path) -> std::io::Result<Option<Held>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(why) => return Err(why),
    };
    let held = serde_json::from_slice(&bytes);
    // An error of `serde_json` may quote what it stumbled over.
    Ok(held
        .inspect_err(|_| crate::diag::failed("reading what is kept of the central workspace", &"it is damaged"))
        .ok())
}
