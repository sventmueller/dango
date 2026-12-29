//! The prompts an iPhone sent that have no receipt yet (E411), kept in a file so a relaunch sends them again under
//! their ids, which the Mac and server carry out once (E410). A prompt that can no longer go stays as well, so its row
//! says it was not sent and its text can be taken back (E413).

mod file;
mod writes;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::{Action, Command, Session, image_field, mac_prefix};

pub use file::{aside, asides, sweep, write_atomic};
pub use writes::{Landing, Writes};

/// How many prompts the outbox keeps at most.
pub const MOST_ENTRIES: usize = 64;
/// How large the outbox's file may grow, in bytes.
pub const MOST_BYTES: usize = 2 * 1024 * 1024;
/// How often an unclear prompt is asked about again by itself before the prompts behind it in its thread go, so one
/// whose peer cannot tell does not hold them up until it expires.
pub const UNCLEAR_TRIES: u32 = 3;
/// How long a prompt that can no longer go is kept for its row after the user saw it there, in milliseconds.
pub const HELD_FOR_MS: f64 = 7.0 * 24.0 * 60.0 * 60.0 * 1000.0;

/// What the Mac last said of a prompt that is still in the outbox.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Note {
    /// It may or may not have taken effect, so it goes again only under its id.
    Unclear,
    /// It was refused for the reason given and goes again only as a new command.
    Refused(String),
    /// Its server tab was closed elsewhere, as said by the reason given; it can only become a draft for a new thread.
    Closed(String),
}

/// Why a prompt in the outbox can no longer go under its id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// The Mac would no longer take the command.
    Expired,
    ImageGone,
}

/// A prompt on its way: the command and the files of its images, in the order of their fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub command: Command,
    #[serde(default)]
    pub images: Vec<PathBuf>,
    /// The thread's user lines when it was sent; `None` where they were not known, so only its id matches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known: Option<Vec<u64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<Note>,
    /// How many answers in a row said unclear since it was last sent by the user's hand.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub unclear: u32,
    /// The server tab the prompt goes to, which stays while the session id behind it changes (docs/phase-30.md).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<String>,
    /// A row showed that it can no longer go, so the user knows of it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub seen: bool,
    /// The workspace and agent of the thread it goes to, so it can become a draft for a new thread once that thread's
    /// tab was closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl Entry {
    /// `command` with the files of its images, as it goes into the outbox.
    pub fn new(command: Command, images: Vec<PathBuf>) -> Entry {
        Entry {
            command,
            images,
            known: None,
            note: None,
            unclear: 0,
            tab: None,
            seen: false,
            workspace: None,
            agent: None,
        }
    }

    /// The thread the prompt goes to.
    pub fn session(&self) -> Option<&str> {
        match &self.command.action {
            Action::Prompt { session, .. } => Some(session),
            _ => None,
        }
    }

    /// The thread or workspace the command goes to, by which the deliverer keeps its order.
    pub fn target(&self) -> &str {
        self.command.action.target()
    }

    pub fn text(&self) -> &str {
        match &self.command.action {
            Action::Prompt { text, .. } => text,
            Action::NewThread { prompt, .. } => prompt.as_deref().unwrap_or_default(),
            Action::Say { text, .. } => text,
            _ => "",
        }
    }

    /// The images' files under the fields the command names them by.
    pub fn assets(&self) -> Vec<(String, PathBuf)> {
        (self.images.iter().enumerate())
            .map(|(at, path)| (image_field(at), path.clone()))
            .collect()
    }

    /// Its images that are still there, with their names, for the first prompt of a new thread in its place, and whether
    /// that one may replace it: where the server takes none there (`takes`), this one stays with its images instead.
    pub fn for_new_thread(&self, takes: bool) -> (Vec<(PathBuf, Option<String>)>, bool) {
        let named = self.command.action.images();
        let left: Vec<(PathBuf, Option<String>)> = (self.images.iter().enumerate())
            .filter(|(_, path)| path.exists())
            .map(|(at, path)| (path.clone(), named.get(at).and_then(|image| image.name.clone())))
            .collect();
        if takes || left.is_empty() {
            (left, true)
        } else {
            (Vec::new(), false)
        }
    }

    /// Why the prompt can no longer go under its id at `now`, if it cannot.
    pub fn hold(&self, now: f64) -> Option<Hold> {
        // What is said to the central agent is no command its server would find too old.
        let expires = !matches!(self.command.action, Action::Say { .. });
        if expires && self.command.expired(now) {
            Some(Hold::Expired)
        } else if !self.images.iter().all(|path| path.exists()) {
            Some(Hold::ImageGone)
        } else {
            None
        }
    }

    /// Whether it goes again under its id at `now` by itself: nothing holds it, the Mac did not refuse it, and it was
    /// not unclear too often.
    fn due(&self, now: f64) -> bool {
        !matches!(self.note, Some(Note::Refused(_) | Note::Closed(_)))
            && self.unclear < UNCLEAR_TRIES
            && self.hold(now).is_none()
    }

    /// Whether the prompt goes to the tab of `listed`: another server may have a tab of the same name.
    fn is_to(&self, listed: &Session) -> bool {
        self.tab.is_some()
            && self.tab == listed.tab
            && (self.session()).is_some_and(|session| mac_prefix(session) == mac_prefix(&listed.id))
    }

    fn size(&self) -> usize {
        serde_json::to_vec(self).map_or(0, |bytes| bytes.len())
    }
}

/// The outbox has no room for another prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Full;

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Outbox {
    #[serde(default)]
    entries: Vec<Entry>,
}

impl Outbox {
    /// What `path` holds: nothing when it is missing, and nothing after moving a file that does not parse aside, so it
    /// is not overwritten; an error where the file could not be read, as while the iPhone is locked.
    pub fn load(path: &Path, now: f64) -> std::io::Result<Outbox> {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Outbox::default()),
            Err(error) => return Err(error),
        };
        match serde_json::from_slice::<Outbox>(&bytes) {
            Ok(mut outbox) => {
                outbox.prune(now);
                Ok(outbox)
            }
            Err(why) => {
                let aside = file::aside(path, now);
                eprintln!(
                    "companion: the outbox does not parse ({why}), moved to {}",
                    aside.display()
                );
                std::fs::rename(path, aside)?;
                Ok(Outbox::default())
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The file's content, empty once there is nothing in it.
    pub fn encode(&self) -> Vec<u8> {
        if self.entries.is_empty() {
            return Vec::new();
        }
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// Keeps `entry` until its receipt, replacing one of the same id; refuses it without changing anything where it
    /// does not fit, as no prompt the Mac may not have is ever dropped to make room.
    pub fn add(&mut self, entry: Entry, _now: f64) -> Result<(), Full> {
        self.swap(None, entry).map(drop)
    }

    /// Keeps `entry` in place of the prompt of command `old`, in one change, so the file holds one of them at any
    /// time; gives the prompt it replaced, if it waited here, and refuses `entry` without changing anything where it
    /// does not fit.
    pub fn swap(&mut self, old: Option<&str>, entry: Entry) -> Result<Option<Entry>, Full> {
        let id = entry.command.id.clone();
        let stays = |kept: &&Entry| kept.command.id != id && Some(kept.command.id.as_str()) != old;
        let (count, bytes) =
            (self.entries.iter().filter(stays)).fold((0, 0), |(count, bytes), kept| (count + 1, bytes + kept.size()));
        if count >= MOST_ENTRIES || bytes + entry.size() > MOST_BYTES {
            return Err(Full);
        }
        let replaced = old.and_then(|old| {
            let at = self.entries.iter().position(|kept| kept.command.id == old)?;
            Some(self.entries.remove(at))
        });
        self.entries.retain(|kept| kept.command.id != id);
        self.entries.push(entry);
        Ok(replaced)
    }

    /// Puts back `entry`, which [`Self::swap`] replaced, in place of command `new`, whose write did not land.
    pub fn unswap(&mut self, new: &str, entry: Option<Entry>) {
        self.entries.retain(|kept| kept.command.id != new);
        if let Some(entry) = entry {
            self.entries.retain(|kept| kept.command.id != entry.command.id);
            self.entries.push(entry);
        }
    }

    /// Sends each prompt to the session its server tab has in `sessions` now, as a server may name a tab anew after a
    /// restart, and notes the tab of a prompt whose session `sessions` list with one; says whether any changed.
    pub fn readdress(&mut self, sessions: &[Session]) -> bool {
        let mut changed = false;
        for kept in &mut self.entries {
            let now = sessions.iter().find(|listed| kept.is_to(listed));
            let Action::Prompt { session, .. } = &mut kept.command.action else {
                continue;
            };
            match &kept.tab {
                Some(_) => {
                    if let Some(now) = now.filter(|now| now.id != *session) {
                        *session = now.id.clone();
                        changed = true;
                    }
                }
                None => {
                    let tab = sessions
                        .iter()
                        .find(|listed| listed.id == *session)
                        .and_then(|listed| listed.tab.clone());
                    changed |= tab.is_some();
                    kept.tab = tab;
                }
            }
            if kept.workspace.is_none()
                && let Some(listed) = sessions.iter().find(|listed| listed.id == *session)
            {
                kept.workspace = Some(listed.workspace.clone());
                kept.agent.clone_from(&listed.agent);
                changed = true;
            }
        }
        changed
    }

    /// Notes each prompt to a server tab that `sessions` list neither by its id nor by its tab, although its server
    /// answered (its id's prefix is among `answering`), as refused for reason `why`: the tab was closed elsewhere, so
    /// its row shows that and it becomes a draft rather than waiting unseen. Gives the commands it noted.
    pub fn close_gone(&mut self, sessions: &[Session], answering: &HashSet<String>, why: &str) -> Vec<String> {
        let mut closed = Vec::new();
        for kept in &mut self.entries {
            let (Action::Prompt { session, .. }, Some(_)) = (&kept.command.action, &kept.tab) else {
                continue;
            };
            let listed = (sessions.iter()).any(|listed| listed.id == *session || kept.is_to(listed));
            let refused = matches!(kept.note, Some(Note::Refused(_) | Note::Closed(_)));
            if listed || refused || !answering.contains(mac_prefix(session)) {
                continue;
            }
            kept.note = Some(Note::Closed(why.to_owned()));
            closed.push(kept.command.id.clone());
        }
        closed
    }

    /// Sends the prompts to thread `old` to `new`, which is that thread under the id its server gives it now; says
    /// whether there were any.
    pub fn rebind(&mut self, old: &str, new: &str) -> bool {
        let mut changed = false;
        for kept in &mut self.entries {
            if let Action::Prompt { session, .. } = &mut kept.command.action
                && session == old
            {
                *session = new.to_owned();
                changed = true;
            }
        }
        changed
    }

    /// Notes that rows showed the prompts of the commands `ids` as no longer going; says whether any was new.
    pub fn seen(&mut self, ids: &[String]) -> bool {
        let mut changed = false;
        for kept in self.entries.iter_mut().filter(|kept| ids.contains(&kept.command.id)) {
            changed |= !std::mem::replace(&mut kept.seen, true);
        }
        changed
    }

    /// Drops the entries of the commands `ids`; says whether there were any.
    pub fn remove(&mut self, ids: &[String]) -> bool {
        let before = self.entries.len();
        self.entries.retain(|kept| !ids.contains(&kept.command.id));
        self.entries.len() != before
    }

    /// Notes what the Mac said of command `id`; says whether it waits here.
    pub fn note(&mut self, id: &str, note: Note) -> bool {
        let Some(kept) = self.entries.iter_mut().find(|kept| kept.command.id == id) else {
            return false;
        };
        if note == Note::Unclear {
            kept.unclear = kept.unclear.saturating_add(1);
        }
        kept.note = Some(note);
        true
    }

    /// The user sends command `id` again under its id: it is due again however often it was unclear; says whether it
    /// waits here.
    pub fn again(&mut self, id: &str) -> bool {
        let found = self.entries.iter_mut().find(|kept| kept.command.id == id);
        found.map(|kept| kept.unclear = 0).is_some()
    }

    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|kept| kept.command.id == id)
    }

    /// Every prompt that waits here, in the order kept.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The prompts that go again under their ids at `now`, by thread in the order they were sent, the threads in the
    /// order of their first prompt.
    pub fn queues(&self, now: f64) -> Vec<Vec<Entry>> {
        let mut due: Vec<&Entry> = self.entries.iter().filter(|kept| kept.due(now)).collect();
        due.sort_by(|a, b| a.command.sent.total_cmp(&b.command.sent));
        let mut queues: Vec<Vec<Entry>> = Vec::new();
        for entry in due {
            match queues.iter_mut().find(|queue| queue[0].target() == entry.target()) {
                Some(queue) => queue.push(entry.clone()),
                None => queues.push(vec![entry.clone()]),
            }
        }
        queues
    }

    /// Every prompt to thread `session` that waits here, also those that can no longer go, so their rows show.
    pub fn of_session(&self, session: &str) -> Vec<Entry> {
        self.of_thread(session, None)
    }

    /// [`Self::of_session`], also with the prompts to server tab `tab` under an id the tab no longer has.
    pub fn of_thread(&self, session: &str, tab: Option<&str>) -> Vec<Entry> {
        let same_server = |kept: &Entry| (kept.session()).is_some_and(|to| mac_prefix(to) == mac_prefix(session));
        (self.entries.iter())
            .filter(|kept| {
                kept.session() == Some(session) || (tab.is_some() && kept.tab.as_deref() == tab && same_server(kept))
            })
            .cloned()
            .collect()
    }

    /// The new threads with a first prompt to workspace `workspace` that wait here, also those that can no longer go,
    /// and the prompts to its tabs that were closed elsewhere.
    pub fn of_workspace(&self, workspace: &str) -> Vec<Entry> {
        (self.entries.iter())
            .filter(|kept| match &kept.command.action {
                Action::NewThread { workspace: w, .. } => w == workspace,
                _ => kept.workspace.as_deref() == Some(workspace) && matches!(kept.note, Some(Note::Closed(_))),
            })
            .cloned()
            .collect()
    }

    /// What was said to the central agent of the server that `server` names and waits here, also what was refused.
    pub fn said_to(&self, server: &str) -> Vec<Entry> {
        (self.entries.iter())
            .filter(|kept| matches!(&kept.command.action, Action::Say { server: to, .. } if to == server))
            .cloned()
            .collect()
    }

    /// Drops what was said to the central agents of the servers whose prefix is `gone`; says whether there was any.
    pub fn forget_said(&mut self, gone: impl Fn(&str) -> bool) -> bool {
        let before = self.entries.len();
        self.entries.retain(|kept| {
            let action = &kept.command.action;
            !matches!(action, Action::Say { .. }) || !gone(mac_prefix(action.target()))
        });
        self.entries.len() != before
    }

    /// The image files the prompts here still need.
    pub fn images(&self) -> HashSet<PathBuf> {
        self.entries
            .iter()
            .flat_map(|kept| kept.images.iter().cloned())
            .collect()
    }

    /// Drops the prompts that could not go, whose rows showed it, and that are older than [`HELD_FOR_MS`] at `now`;
    /// one no row showed stays, so nothing the user wrote goes unseen.
    fn prune(&mut self, now: f64) {
        self.entries
            .retain(|kept| kept.due(now) || !kept.seen || now - kept.command.sent <= HELD_FOR_MS);
    }
}

/// How long the deliverer waits after `failures` sends in a row went without an answer: doubling from two seconds
/// up to a minute.
pub fn backoff(failures: u32) -> Duration {
    let seconds = 2u64.saturating_mul(1u64 << failures.min(5)).min(60);
    Duration::from_secs(seconds)
}

#[cfg(test)]
mod tests;
