//! The drafts (docs/phase-43.md, E628): what the central agent wrote for others, sealed until the user sends it. A
//! draft goes out only at the revision the user saw and is kept as on its way before it leaves, so that neither a
//! second click nor an end of the server in between sends it twice.

use std::fmt;
use std::io;
use std::path::Path;
use std::sync::Arc;

use ide_core::explain::{Explain, Explained};
use ide_core::small_file::{self, Links};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use splat_i18n::{t, tf};

use crate::seal::{Vault, random};
use crate::wire::{self, Draft, DraftAttachment, DraftState, DraftText, Marks};

pub(crate) const FILE: &str = "drafts";
/// What the name of an attachment begins with.
pub(crate) const ATTACHED: &str = "draft-";
/// The most drafts that wait at once.
const OPEN: usize = 50;
/// The most characters of a text, a subject and all other arguments together.
const TEXT: usize = 200_000;
/// The most files of a draft, and the most bytes they have together.
pub const FILES: usize = 20;
pub const BYTES: u64 = 18 * 1024 * 1024;
/// The most characters of a file's name.
const NAME: usize = 120;
/// How long one that was sent stays, in seconds.
const SENT: u64 = 30 * 24 * 60 * 60;

/// Under which names the action takes what the user reads as recipients, subject and text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Names {
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub subject: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    draft: Draft,
    names: Names,
    /// The mark of the connection and the action it was written for.
    mark: String,
}

/// Why a draft stays as it is.
#[derive(Debug)]
pub enum Undone {
    Gone,
    /// It is not as whoever wants something of it saw it.
    Stale,
    /// It is on its way or was sent.
    Left,
    /// Nobody knows whether it was sent.
    Unclear,
    /// The user wrote in it, so the agent leaves it alone.
    Theirs,
    /// Its text is missing or too long.
    Text,
    NoFiles,
    /// There are too many files, or they are too large.
    Files,
    Full,
    Kept(io::Error),
}

impl From<io::Error> for Undone {
    fn from(error: io::Error) -> Undone {
        Undone::Kept(error)
    }
}

impl fmt::Display for Undone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let words = match self {
            Undone::Gone => t("Diesen Entwurf gibt es nicht mehr."),
            Undone::Stale => t("Der Entwurf hat sich inzwischen geändert. Lies ihn noch einmal."),
            Undone::Left => t("Der Entwurf wurde schon gesendet."),
            Undone::Unclear => {
                t("Ob dieser Entwurf angekommen ist, weiß niemand. Sieh beim Empfänger oder im Dienst nach.")
            }
            Undone::Theirs => t("Der Nutzer hat diesen Entwurf selbst geändert."),
            Undone::Text => {
                return f.write_str(&tf("Ein Entwurf hat 1 bis {} Zeichen.", &[&TEXT.to_string()]));
            }
            Undone::NoFiles => t("Dieser Dienst nimmt keine Anhänge."),
            Undone::Files => t("Die Anhänge sind zu groß. Zusammen dürfen es 18 MB in höchstens 20 Dateien sein."),
            Undone::Full => t("Es warten schon zu viele Entwürfe. Sende oder verwirf zuerst einige."),
            Undone::Kept(error) => return error.fmt(f),
        };
        f.write_str(words)
    }
}

/// Who changes a draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hand {
    Agent {
        /// Whose content it has before it.
        marks: Marks,
    },
    /// The user, who saw this revision.
    User { revision: u64 },
}

/// All that is needed to send a draft.
#[derive(Debug, Clone, PartialEq)]
pub struct Letter {
    pub draft: Draft,
    /// The arguments of the action, whole.
    pub arguments: Value,
    /// The mark of the connection and the action it was written for.
    pub mark: String,
}

/// How sending a draft ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sent {
    Done,
    /// Nothing left, for this reason.
    Not(String),
    /// The connection or the action is another one than the user saw, so it waits anew.
    Changed {
        target: String,
        mark: String,
        note: String,
    },
    Unclear(String),
}

pub struct Drafts {
    vault: Arc<Vault>,
    kept: Vec<Kept>,
}

/// How many bytes one more file of `draft` may have.
pub fn room(draft: &Draft) -> Result<u64, Undone> {
    let taken = (draft.attachments.iter()).fold(0, |all: u64, file| all.saturating_add(file.size));
    let has_place = draft.attachments.len() < FILES;
    has_place.then(|| BYTES.saturating_sub(taken)).ok_or(Undone::Files)
}

/// What the file at `path` is called on a draft, without the folders before it.
pub fn name_of(path: &Path) -> Result<String, Explained> {
    let name = path.file_name();
    let name = name.ok_or_else(|| Explained(t("Anhängen lassen sich nur einzelne Dateien.").to_owned()))?;
    Ok(name.to_string_lossy().chars().take(NAME).collect())
}

/// The name and the content of the file at `path`, of which no more than `room` bytes are ever read.
pub fn enclosed(path: &Path, room: u64) -> Result<(String, Vec<u8>), Explained> {
    let content = small_file::read(path, room, Links::Follow).map_err(|error| {
        Explained(match error.kind() {
            io::ErrorKind::FileTooLarge => Undone::Files.to_string(),
            io::ErrorKind::InvalidInput => t("Anhängen lassen sich nur einzelne Dateien.").to_owned(),
            _ => tf(
                "„{}“ lässt sich nicht lesen: {}",
                &[&path.display().to_string(), &error.explain()],
            ),
        })
    })?;
    Ok((name_of(path)?, content))
}

fn file_name(draft: &str, attachment: &str) -> String {
    format!("{ATTACHED}{draft}-{attachment}")
}

/// The names of the attachments the drafts in `vault` have.
pub(crate) fn attached(vault: &Vault) -> io::Result<Vec<String>> {
    let kept: Vec<Kept> = vault.read(FILE)?.unwrap_or_default();
    let names = kept.iter().flat_map(|kept| {
        let files = kept.draft.attachments.iter();
        files.map(|file| file_name(&kept.draft.id, &file.id))
    });
    Ok(names.collect())
}

/// What `content` keeps, as it goes to another server.
pub(crate) fn carried(content: &[u8]) -> serde_json::Result<Vec<u8>> {
    let mut kept: Vec<Kept> = serde_json::from_slice(content)?;
    cut_off(&mut kept);
    serde_json::to_vec(&kept)
}

/// Whether one of `kept` was on its way, which counts as unclear from now on.
fn cut_off(kept: &mut [Kept]) -> bool {
    let mut any = false;
    for one in kept.iter_mut().filter(|kept| kept.draft.state == DraftState::Sending) {
        one.draft.state = DraftState::Unclear;
        t("Der Server wurde beendet, während der Entwurf unterwegs war.").clone_into(&mut one.draft.note);
        any = true;
    }
    any
}

/// `text` where it and the rest are neither missing nor too long.
fn checked(text: DraftText) -> Result<DraftText, Undone> {
    let rest = serde_json::to_string(&text.arguments).map_err(io::Error::other)?;
    let subject = text.subject.as_deref().unwrap_or_default();
    let to: usize = text.to.iter().map(|to| to.chars().count()).sum();
    let all = text.text.chars().count() + subject.chars().count() + to + rest.chars().count();
    if text.text.trim().is_empty() || all > TEXT {
        return Err(Undone::Text);
    }
    Ok(text)
}

impl Drafts {
    /// What `vault` keeps. One that was on its way as the server ended may have arrived or not.
    pub fn open(vault: Arc<Vault>) -> io::Result<Drafts> {
        let kept: Vec<Kept> = vault.read(FILE)?.unwrap_or_default();
        let mut drafts = Drafts { vault, kept };
        let mut kept = drafts.kept.clone();
        if cut_off(&mut kept) {
            drafts.keep(kept)?;
        }
        Ok(drafts)
    }

    /// Takes `kept` once it is on the disk.
    fn keep(&mut self, kept: Vec<Kept>) -> io::Result<()> {
        self.vault.write(FILE, &kept)?;
        self.kept = kept;
        Ok(())
    }

    fn change<T>(&mut self, id: &str, change: impl FnOnce(&mut Kept) -> Result<T, Undone>) -> Result<T, Undone> {
        let mut kept = self.kept.clone();
        let one = kept.iter_mut().find(|kept| kept.draft.id == id);
        let done = change(one.ok_or(Undone::Gone)?)?;
        self.keep(kept)?;
        Ok(done)
    }

    /// The latest first.
    pub fn read(&self) -> wire::Drafts {
        let mut drafts: Vec<Draft> = self.kept.iter().map(|kept| kept.draft.clone()).collect();
        drafts.reverse();
        drafts.sort_by_key(|draft| std::cmp::Reverse(draft.at));
        wire::Drafts { drafts }
    }

    pub fn get(&self, id: &str) -> Option<&Draft> {
        let kept = self.kept.iter().find(|kept| kept.draft.id == id)?;
        Some(&kept.draft)
    }

    /// Those that wait for the user, the first written first.
    pub fn waiting(&self) -> impl Iterator<Item = &Draft> {
        let waits = |draft: &&Draft| matches!(draft.state, DraftState::Open | DraftState::Unclear);
        self.kept.iter().map(|kept| &kept.draft).filter(waits)
    }

    /// Whether there is room for one more.
    pub fn has_room(&self) -> Result<(), Undone> {
        (self.waiting().count() < OPEN).then_some(()).ok_or(Undone::Full)
    }

    /// Takes the new `draft`, whose action takes its parts under `names`; `mark` stands for that action.
    pub fn add(&mut self, draft: Draft, names: Names, mark: String) -> Result<(), Undone> {
        self.has_room()?;
        checked(DraftText {
            to: draft.to.clone(),
            subject: draft.subject.clone(),
            text: draft.text.clone(),
            arguments: draft.arguments.clone(),
        })?;
        let mut kept = self.kept.clone();
        kept.push(Kept { draft, names, mark });
        Ok(self.keep(kept)?)
    }

    /// Writes the draft `id` anew.
    pub fn write(&mut self, id: &str, hand: Hand, text: DraftText, now: u64) -> Result<(), Undone> {
        let text = checked(text)?;
        self.change(id, |kept| {
            let draft = touched(kept, hand, now)?;
            draft.to = text.to;
            // An action without a title gets none by a client that sends one.
            draft.subject = draft.subject.is_some().then(|| text.subject.unwrap_or_default());
            draft.text = text.text;
            draft.arguments = text.arguments;
            Ok(())
        })
    }

    /// Puts a file called `name` with the draft `id`.
    pub fn attach(&mut self, id: &str, hand: Hand, (name, content): (&str, Vec<u8>), now: u64) -> Result<(), Undone> {
        let size = u64::try_from(content.len()).unwrap_or(u64::MAX);
        let attachment = DraftAttachment {
            id: random::<8>()?,
            name: name.to_owned(),
            size,
        };
        let draft = self.get(id).ok_or(Undone::Gone)?;
        if !draft.takes_files {
            return Err(Undone::NoFiles);
        }
        if size > room(draft)? {
            return Err(Undone::Files);
        }
        let file = file_name(id, &attachment.id);
        self.vault.write_bytes(&file, content)?;
        let added = self.change(id, |kept| {
            touched(kept, hand, now)?.attachments.push(attachment);
            Ok(())
        });
        if added.is_err() {
            self.drop_file(&file);
        }
        added
    }

    pub fn detach(&mut self, id: &str, hand: Hand, attachment: &str, now: u64) -> Result<(), Undone> {
        self.change(id, |kept| {
            let draft = touched(kept, hand, now)?;
            draft.attachments.retain(|file| file.id != attachment);
            Ok(())
        })?;
        self.drop_file(&file_name(id, attachment));
        Ok(())
    }

    /// The name and the content of an attachment.
    pub fn file(&self, id: &str, attachment: &str) -> Result<(String, Vec<u8>), Undone> {
        let draft = self.get(id).ok_or(Undone::Gone)?;
        let file = draft.attachments.iter().find(|file| file.id == attachment);
        let file = file.ok_or(Undone::Gone)?;
        let content = self.vault.read_bytes(&file_name(id, attachment))?;
        Ok((file.name.clone(), content.ok_or(Undone::Gone)?))
    }

    fn drop_file(&self, file: &str) {
        if let Err(error) = self.vault.remove(file) {
            ide_core::diag::report("dropping a file of a draft", error);
        }
    }

    fn drop_files(&self, draft: &Draft) {
        for file in &draft.attachments {
            self.drop_file(&file_name(&draft.id, &file.id));
        }
    }

    /// Throws the draft `id` away as the user saw it at `revision`; one that is on its way stays.
    pub fn discard(&mut self, id: &str, revision: u64) -> Result<(), Undone> {
        let draft = self.get(id).ok_or(Undone::Gone)?.clone();
        if draft.state == DraftState::Sending {
            return Err(Undone::Left);
        }
        if draft.revision != revision {
            return Err(Undone::Stale);
        }
        let mut kept = self.kept.clone();
        kept.retain(|kept| kept.draft.id != id);
        self.keep(kept)?;
        self.drop_files(&draft);
        Ok(())
    }

    /// Has the draft `id` count as on its way, for whoever calls to send; none where it already is or was sent just as
    /// it was at `revision`.
    pub fn take(&mut self, id: &str, revision: u64, now: u64) -> Result<Option<Letter>, Undone> {
        let draft = self.get(id).ok_or(Undone::Gone)?;
        if draft.revision != revision {
            return Err(Undone::Stale);
        }
        match draft.state {
            DraftState::Open => {}
            DraftState::Sending | DraftState::Sent => return Ok(None),
            DraftState::Unclear => return Err(Undone::Unclear),
        }
        self.change(id, |kept| {
            kept.draft.state = DraftState::Sending;
            kept.draft.note.clear();
            kept.draft.at = now;
            Ok(Some(Letter {
                draft: kept.draft.clone(),
                arguments: arguments(&kept.draft, &kept.names),
                mark: kept.mark.clone(),
            }))
        })
    }

    /// Keeps how sending the draft `id` ended.
    pub fn settle(&mut self, id: &str, sent: Sent, now: u64) -> Result<(), Undone> {
        self.change(id, |kept| {
            let draft = &mut kept.draft;
            if draft.state != DraftState::Sending {
                return Err(Undone::Stale);
            }
            draft.at = now;
            match sent {
                Sent::Done => {
                    draft.state = DraftState::Sent;
                    draft.by_ai = false;
                }
                Sent::Not(why) => {
                    draft.state = DraftState::Open;
                    draft.note = why;
                }
                Sent::Changed { target, mark, note } => {
                    draft.state = DraftState::Open;
                    draft.revision += 1;
                    draft.target = target;
                    draft.note = note;
                    kept.mark = mark;
                }
                Sent::Unclear(why) => {
                    draft.state = DraftState::Unclear;
                    draft.note = why;
                }
            }
            Ok(())
        })
    }

    /// Drops what was sent long ago.
    pub fn prune(&mut self, now: u64) -> io::Result<()> {
        let is_old = |draft: &Draft| draft.state == DraftState::Sent && draft.at.saturating_add(SENT) <= now;
        let old: Vec<Draft> = (self.kept.iter().map(|kept| &kept.draft))
            .filter(|draft| is_old(draft))
            .cloned()
            .collect();
        if old.is_empty() {
            return Ok(());
        }
        let mut kept = self.kept.clone();
        kept.retain(|kept| !is_old(&kept.draft));
        self.keep(kept)?;
        for draft in &old {
            self.drop_files(draft);
        }
        Ok(())
    }
}

/// The draft for a change by `hand`, already counted as one.
fn touched(kept: &mut Kept, hand: Hand, now: u64) -> Result<&mut Draft, Undone> {
    let draft = &mut kept.draft;
    match draft.state {
        DraftState::Open => {}
        DraftState::Sending | DraftState::Sent => return Err(Undone::Left),
        DraftState::Unclear => return Err(Undone::Unclear),
    }
    match hand {
        Hand::Agent { marks } if draft.by_ai => draft.marks = draft.marks.with(marks),
        Hand::Agent { .. } => return Err(Undone::Theirs),
        Hand::User { revision } if draft.revision != revision => return Err(Undone::Stale),
        Hand::User { .. } => draft.by_ai = false,
    }
    draft.revision += 1;
    draft.note.clear();
    draft.at = now;
    Ok(draft)
}

/// All that `draft` sends, by the names of its action.
pub fn arguments(draft: &Draft, names: &Names) -> Value {
    let mut sent = draft.arguments.clone();
    if let Some(name) = &names.to {
        sent.insert(name.clone(), draft.to.clone().into());
    }
    if let (Some(name), Some(subject)) = (&names.subject, &draft.subject) {
        sent.insert(name.clone(), subject.clone().into());
    }
    sent.insert(names.text.clone(), draft.text.clone().into());
    Value::Object(sent)
}

#[cfg(test)]
mod tests;
