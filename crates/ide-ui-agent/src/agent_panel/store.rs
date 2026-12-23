//! The thread index, the bookmarks and the folders' past sessions as the main thread sees them. Changes go to the
//! upkeep lane in the order they were made, a thread's newer record taking the place of one still waiting; what is read
//! there is kept here for the main thread.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

use ide_core::lane::{Answer, READS};
use ide_thread::{IndexEntry, ThreadId, ThreadIndex};

use crate::{Agent, Resume};
use ide_ui_common::util::main_soon;

/// How many past sessions of a folder are kept.
const KEPT: usize = 500;

/// A change to the index or the bookmarks.
enum Change {
    /// A thread as it is now, on a subscription or not, under the title the user gave it.
    Record {
        entry: IndexEntry,
        subscription: bool,
        title: Option<String>,
    },
    Rename(ThreadId, String),
    Archive(ThreadId, bool),
    /// An entry of its own, such as a session as it stood before a rewind.
    Upsert(IndexEntry),
    Remove(ThreadId),
    Bookmark(ThreadId, bool),
    /// Reads the bookmarks, which no change came for yet.
    ReadBookmarks,
}

impl Change {
    /// The folders whose past sessions the change may alter.
    fn touches(&self) -> Touched {
        match self {
            Change::Record { entry, .. } | Change::Upsert(entry) => {
                entry.cwd.clone().map_or(Touched::All, Touched::One)
            }
            Change::Rename(..) | Change::Archive(..) | Change::Remove(_) => Touched::All,
            Change::Bookmark(..) | Change::ReadBookmarks => Touched::None,
        }
    }

    fn thread(&self) -> Option<&ThreadId> {
        match self {
            Change::Record { entry, .. } | Change::Upsert(entry) => Some(&entry.id),
            Change::Rename(id, _) | Change::Archive(id, _) | Change::Bookmark(id, _) | Change::Remove(id) => Some(id),
            Change::ReadBookmarks => None,
        }
    }
}

/// The folders a change may alter the past sessions of.
#[derive(Debug, PartialEq)]
enum Touched {
    None,
    One(PathBuf),
    All,
}

/// Those of `known` whose past sessions `changes` may alter.
fn touched(changes: &[Change], known: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let touches: Vec<Touched> = changes.iter().map(Change::touches).collect();
    known
        .into_iter()
        .filter(|folder| {
            touches.iter().any(|touch| match touch {
                Touched::None => false,
                Touched::One(cwd) => cwd == folder,
                Touched::All => true,
            })
        })
        .collect()
}

/// What the main thread keeps of the index and the bookmarks.
#[derive(Default)]
pub(super) struct Store {
    /// Changes made while the ones before are still being written.
    waiting: RefCell<Vec<Change>>,
    writing: Cell<bool>,
    /// Batches sent to the upkeep lane and not written yet, which quitting waits for.
    unwritten: Arc<AtomicUsize>,
    writes: std::cell::OnceCell<ide_core::lane::InOrder>,
    bookmarks: RefCell<Option<BTreeSet<String>>>,
    /// The past sessions of each folder, newest first, as read last.
    past: RefCell<HashMap<PathBuf, Vec<(Resume, SystemTime)>>>,
    /// Folders whose sessions are being read, and those to read again once that is done.
    reading: RefCell<HashSet<PathBuf>>,
    again: RefCell<HashSet<PathBuf>>,
}

/// Records `entry` of a thread, on a subscription or not, with the title the user gave it.
pub(crate) fn record(entry: IndexEntry, subscription: bool, title: Option<String>) {
    change(Change::Record {
        entry,
        subscription,
        title,
    });
}

pub(crate) fn rename(id: &ThreadId, title: &str) {
    change(Change::Rename(id.clone(), title.to_string()));
}

pub(crate) fn set_archived(id: &ThreadId, archived: bool) {
    change(Change::Archive(id.clone(), archived));
}

/// Lists `entry` in the index of its own.
pub(crate) fn upsert(entry: IndexEntry) {
    change(Change::Upsert(entry));
}

pub(crate) fn remove(id: &ThreadId) {
    change(Change::Remove(id.clone()));
}

/// `is_bookmarked` with the bookmarks `state` keeps.
pub(crate) fn is_bookmarked_in(state: &crate::State, id: &ThreadId) -> bool {
    let known = (state.agent_panels.store.bookmarks.borrow().as_ref()).map(|marks| marks.contains(id.as_str()));
    known.unwrap_or_else(|| {
        read_bookmarks(state);
        false
    })
}

/// Reads the bookmarks `state` keeps on the upkeep lane unless they were read.
pub(super) fn read_bookmarks(state: &crate::State) {
    let s = &state.agent_panels.store;
    let unread =
        s.bookmarks.borrow().is_none() && !s.waiting.borrow().iter().any(|c| matches!(c, Change::ReadBookmarks));
    if unread {
        change_in(state, Change::ReadBookmarks);
    }
}

/// Bookmarks the thread `id` among the bookmarks `state` keeps or takes the bookmark away.
pub(crate) fn set_bookmarked(state: &crate::State, id: &ThreadId, on: bool) {
    if let Some(marks) = state.agent_panels.store.bookmarks.borrow_mut().as_mut() {
        if on {
            marks.insert(id.as_str().to_string());
        } else {
            marks.remove(id.as_str());
        }
    }
    change_in(state, Change::Bookmark(id.clone(), on));
}

/// The sessions of `cwd` that can be resumed, newest first, as `state` read them last; reads them again in the
/// background.
pub(crate) fn past_sessions_cached(state: &crate::State, cwd: &Path, limit: usize) -> Vec<(Resume, SystemTime)> {
    read_past(state, cwd);
    (state.agent_panels.store.past.borrow().get(cwd))
        .map(|past| past.iter().take(limit).cloned().collect())
        .unwrap_or_default()
}

/// A past session and the agent that ran it.
pub type PastSession = (Agent, Resume);

/// The session `session` of the folder `root` and the agent that ran it: the agent its thread names, else Claude, whose
/// sessions started in a terminal have no thread. Reads the disk.
pub fn past_session(root: &Path, session: &str) -> Option<PastSession> {
    ide_core::main_guard::blocking("looking for a past session");
    let index = ThreadIndex::open(&ThreadIndex::default_dir());
    let resume = super::find_past_session(&index, root, session)?;
    let agent = Agent::of_thread(&agent_id_of(&index, &resume));
    Some((agent, resume))
}

/// How long the main thread waits for a past session, well past what a busy local disk takes.
const SESSION_WAIT: Duration = Duration::from_millis(250);

/// As [`past_session`] for the main thread, which waits for the disk only so long: a workspace coming back opens its
/// tabs in their saved order.
pub fn past_session_in_time(root: &Path, session: &str) -> Option<PastSession> {
    let (root, wanted) = (root.to_path_buf(), session.to_string());
    match READS.ask_within(SESSION_WAIT, move || past_session(&root, &wanted)) {
        Ok(Answer::Now(found)) => found.flatten(),
        Ok(Answer::Later(_)) | Err(_) => {
            ide_core::diag::report("looking for a past session", format!("{session} was not read in time"));
            None
        }
    }
}

/// The id of the agent that ran `resume`: the one its thread in `index` names, else Claude's, whose sessions started in
/// a terminal have no thread.
pub(crate) fn agent_id_of(index: &ThreadIndex, resume: &Resume) -> String {
    resume
        .thread
        .as_ref()
        .and_then(|id| index.get(id))
        .map(|entry| entry.agent.clone())
        .or_else(|| resume.agent.clone())
        .unwrap_or_else(|| ide_session::agents::CLAUDE.to_string())
}

/// Reads the past sessions of `cwd` into `state` in the background, or once more after the reading under way.
pub(crate) fn read_past(state: &crate::State, cwd: &Path) {
    let s = &state.agent_panels.store;
    if s.reading.borrow().contains(cwd) {
        s.again.borrow_mut().insert(cwd.to_path_buf());
        return;
    }
    s.reading.borrow_mut().insert(cwd.to_path_buf());
    let folder = cwd.to_path_buf();
    let read = move || {
        let past = super::past_sessions(&folder, KEPT);
        main_soon(move || {
            let state = crate::host::state();
            let s = &state.agent_panels.store;
            s.reading.borrow_mut().remove(&folder);
            s.past.borrow_mut().insert(folder.clone(), past);
            let again = s.again.borrow_mut().remove(&folder);
            if again {
                read_past(&state, &folder);
            }
        });
    };
    if ide_ui_common::util::spawn("agent-past", read).is_err() {
        s.reading.borrow_mut().remove(cwd);
    }
}

/// Waits until the changes made so far are on disk, or `limit` passed, as the app quits.
pub fn wait_for_writes(limit: Duration) {
    let state = crate::host::state();
    state.agent_panels.store.writing.set(false);
    send(&state);
    let unwritten = state.agent_panels.store.unwritten.clone();
    let until = Instant::now() + limit;
    while unwritten.load(Ordering::SeqCst) > 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Adds `change` to those waiting to be written and sends them.
fn change(change: Change) {
    change_in(&crate::host::state(), change);
}

/// `change` with the changes `state` waits to write.
fn change_in(state: &crate::State, change: Change) {
    {
        let mut waiting = state.agent_panels.store.waiting.borrow_mut();
        let replaces = match &change {
            Change::Record { entry, .. } => waiting
                .iter()
                .rposition(|c| c.thread() == Some(&entry.id))
                .filter(|&n| matches!(waiting[n], Change::Record { .. })),
            _ => None,
        };
        match replaces {
            Some(n) => waiting[n] = change,
            None => waiting.push(change),
        }
    }
    send(state);
}

/// Sends the changes `state` waits to write to the upkeep lane, the app's own files, unless a batch is being written,
/// which sends them once it is done; a session's bookkeeping never holds up a save on the disk lane this way (E331).
fn send(state: &crate::State) {
    let s = &state.agent_panels.store;
    if s.writing.get() || s.waiting.borrow().is_empty() {
        return;
    }
    s.writing.set(true);
    s.unwritten.fetch_add(1, Ordering::SeqCst);
    let (changes, unwritten) = (std::mem::take(&mut *s.waiting.borrow_mut()), s.unwritten.clone());
    let folders = touched(&changes, s.past.borrow().keys().cloned());
    s.writes
        .get_or_init(|| ide_core::lane::InOrder::new(&ide_core::lane::UPKEEP))
        .run(move || {
            let marks = ide_core::lane::contained(|| apply(changes)).flatten();
            unwritten.fetch_sub(1, Ordering::SeqCst);
            main_soon(move || written(&crate::host::state(), marks, folders));
        });
}

/// Takes in a written batch and the bookmarks it read: the panels and the sessions of `folders`, which the batch may
/// have altered, are read again.
fn written(state: &crate::State, marks: Option<BTreeSet<String>>, folders: Vec<PathBuf>) {
    let s = &state.agent_panels.store;
    s.writing.set(false);
    let mut first = false;
    let marked_since = s.waiting.borrow().iter().any(|c| matches!(c, Change::Bookmark(..)));
    if let Some(marks) = marks.filter(|_| !marked_since) {
        first = s.bookmarks.replace(Some(marks)).is_none();
    }
    if first {
        for tab in state.tabs() {
            tab.bookmarks_read(state);
        }
    }
    super::reload_all(state);
    for folder in folders {
        read_past(state, &folder);
    }
    send(state);
}

/// Writes `changes` in their order; the bookmarks after them, if any of them read or wrote those.
fn apply(changes: Vec<Change>) -> Option<BTreeSet<String>> {
    let mut index: Option<ThreadIndex> = None;
    let mut marks: Option<BTreeSet<String>> = None;
    for change in changes {
        match change {
            Change::Record {
                mut entry,
                subscription,
                title,
            } => {
                // One write, as a panel that reads between two would list the thread's own title.
                if let Some(title) = title {
                    entry.title = title;
                }
                let _ = index_of(&mut index).record_entry(entry, subscription);
            }
            Change::Rename(id, title) => {
                let _ = index_of(&mut index).rename(&id, &title);
            }
            Change::Archive(id, archived) => {
                if let Err(error) = index_of(&mut index).set_archived(&id, archived) {
                    ide_core::diag::report("archiving a session", error);
                }
            }
            Change::Upsert(entry) => {
                if let Err(error) = index_of(&mut index).upsert(entry) {
                    ide_core::diag::report("keeping a session before a rewind", error);
                }
            }
            Change::Remove(id) => {
                let _ = index_of(&mut index).remove(&id);
            }
            Change::Bookmark(id, on) => {
                let marks = marks.get_or_insert_with(super::bookmarks);
                if on {
                    marks.insert(id.as_str().to_string());
                } else {
                    marks.remove(id.as_str());
                }
                if let Err(error) = super::write_bookmarks(marks) {
                    ide_core::diag::report("bookmarks", error);
                }
            }
            Change::ReadBookmarks => {
                marks.get_or_insert_with(super::bookmarks);
            }
        }
    }
    marks
}

/// The index opened once for a batch.
fn index_of(index: &mut Option<ThreadIndex>) -> &mut ThreadIndex {
    index.get_or_insert_with(|| ThreadIndex::open(&ThreadIndex::default_dir()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_batch_reads_only_the_folders_it_may_have_altered() {
        let folders = || ["/a", "/b"].map(PathBuf::from);
        let id = ThreadId::default;
        let in_a = IndexEntry {
            cwd: Some("/a".into()),
            ..IndexEntry::of(
                &ide_thread::Thread::new(id(), "claude", Path::new("/a")),
                SystemTime::UNIX_EPOCH,
            )
        };
        assert_eq!(touched(&[Change::Upsert(in_a)], folders()), [PathBuf::from("/a")]);
        assert_eq!(touched(&[Change::Archive(id(), true)], folders()), folders());
        assert!(touched(&[Change::Bookmark(id(), true), Change::ReadBookmarks], folders()).is_empty());
    }
}
