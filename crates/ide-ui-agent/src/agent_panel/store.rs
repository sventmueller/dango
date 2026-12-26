//! The thread index, the bookmarks and the folders' past sessions as the main thread sees them. Changes go to the
//! upkeep lane in the order they were made, a thread's newer record taking the place of one still waiting; what is read
//! there is kept for the main thread.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime};

use ide_thread::{IndexEntry, ThreadId};
use ide_ui_common::util::main_soon;

use crate::thread_records::{Change, KEPT, apply, past_sessions, touched};
use crate::{AgentTab, Resume, State};

/// Records `entry` of a thread, on a subscription or not, with the title the user gave it.
pub(crate) fn record(state: &Rc<State>, entry: IndexEntry, subscription: bool, title: Option<String>) {
    let record = Change::Record {
        entry,
        subscription,
        title,
    };
    change(state, record);
}

pub(crate) fn rename(state: &Rc<State>, id: &ThreadId, title: &str) {
    change(state, Change::Rename(id.clone(), title.to_string()));
}

pub(crate) fn set_archived(state: &Rc<State>, id: &ThreadId, archived: bool) {
    change(state, Change::Archive(id.clone(), archived));
}

/// Lists `entry` in the index of its own.
pub(crate) fn upsert(state: &Rc<State>, entry: IndexEntry) {
    change(state, Change::Upsert(entry));
}

pub(crate) fn remove(state: &Rc<State>, id: &ThreadId) {
    change(state, Change::Remove(id.clone()));
}

/// `is_bookmarked` with the bookmarks `state` keeps.
pub(crate) fn is_bookmarked_in(state: &Rc<State>, id: &ThreadId) -> bool {
    let known = (state.agent_panels.store.bookmarks.borrow().as_ref()).map(|marks| marks.contains(id.as_str()));
    known.unwrap_or_else(|| {
        read_bookmarks(state);
        false
    })
}

/// Reads the bookmarks `state` keeps on the upkeep lane unless they were read.
pub(super) fn read_bookmarks(state: &Rc<State>) {
    let s = &state.agent_panels.store;
    let unread =
        s.bookmarks.borrow().is_none() && !s.waiting.borrow().iter().any(|c| matches!(c, Change::ReadBookmarks));
    if unread {
        change(state, Change::ReadBookmarks);
    }
}

/// Bookmarks the thread `id` among the bookmarks `state` keeps or takes the bookmark away.
pub(crate) fn set_bookmarked(state: &Rc<State>, id: &ThreadId, on: bool) {
    if let Some(marks) = state.agent_panels.store.bookmarks.borrow_mut().as_mut() {
        if on {
            marks.insert(id.as_str().to_string());
        } else {
            marks.remove(id.as_str());
        }
    }
    change(state, Change::Bookmark(id.clone(), on));
}

/// The sessions of `cwd` that can be resumed, newest first, as `state` read them last; reads them again in the
/// background.
pub(crate) fn past_sessions_cached(state: &Rc<State>, cwd: &Path, limit: usize) -> Vec<(Resume, SystemTime)> {
    read_past(state, cwd);
    (state.agent_panels.store.past.borrow().get(cwd))
        .map(|past| past.iter().take(limit).cloned().collect())
        .unwrap_or_default()
}

/// Reads the past sessions of `cwd` into `state` in the background, or once more after the reading under way.
pub(crate) fn read_past(state: &Rc<State>, cwd: &Path) {
    let store = &state.agent_panels.store;
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let Some(ticket) = store.begin_past(cwd) else { return };
    let back = state.back(mtm);
    let (folder, reading) = (cwd.to_path_buf(), ticket.clone());
    let read = move || {
        let past = ide_core::lane::contained(|| past_sessions(&folder, KEPT));
        main_soon(move || {
            back.with(|state| {
                if state.agent_panels.store.past_read(&folder, &reading, past) {
                    read_past(state, &folder);
                }
            });
        });
    };
    if ide_ui_common::util::spawn("agent-past", read).is_err() {
        store.past_read(cwd, &ticket, None);
    }
}

/// Waits until the changes made so far are on disk, or `limit` passed, as the app quits.
pub fn wait_for_writes(state: &Rc<State>, limit: Duration) {
    state.agent_panels.store.writing.set(false);
    send(state);
    let unwritten = state.agent_panels.store.unwritten.clone();
    let until = Instant::now() + limit;
    while unwritten.load(Ordering::SeqCst) > 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Adds `change` to those `state` waits to write and sends them.
fn change(state: &Rc<State>, change: Change) {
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
/// which sends them once it is done; a session's bookkeeping never holds up a save on the disk lane this way.
fn send(state: &Rc<State>) {
    let s = &state.agent_panels.store;
    if s.writing.get() || s.waiting.borrow().is_empty() {
        return;
    }
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let back = state.back(mtm);
    s.writing.set(true);
    s.unwritten.fetch_add(1, Ordering::SeqCst);
    let (changes, unwritten) = (std::mem::take(&mut *s.waiting.borrow_mut()), s.unwritten.clone());
    let folders = touched(&changes, s.past.borrow().keys().cloned());
    s.writes
        .get_or_init(|| ide_core::lane::InOrder::new(&ide_core::lane::UPKEEP))
        .run(move || {
            let marks = ide_core::lane::contained(|| apply(changes)).flatten();
            unwritten.fetch_sub(1, Ordering::SeqCst);
            main_soon(move || {
                back.with(|state| written(state, marks, folders));
            });
        });
}

/// Takes in a written batch and the bookmarks it read: the panels and the sessions of `folders`, which the batch may
/// have altered, are read again.
fn written(state: &Rc<State>, marks: Option<BTreeSet<String>>, folders: Vec<PathBuf>) {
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

impl AgentTab {
    /// Records the session in the thread index, which the past sessions read.
    pub(crate) fn persist(&self) {
        let Some(agents) = self.agents() else { return };
        let state = self.state.borrow();
        if state.thread().session().is_none() && state.thread().entries(&ide_thread::Lane::Main).is_empty() {
            return;
        }
        record(
            &agents,
            ide_thread::IndexEntry::of(state.thread(), SystemTime::now()),
            state.thread().usage().subscription,
            state.custom_title().map(str::to_string),
        );
    }

    /// Takes in the bookmarks `state` read after the tab opened.
    pub(super) fn bookmarks_read(&self, state: &Rc<State>) {
        let on = is_bookmarked_in(state, self.thread_id());
        self.state.borrow_mut().set_bookmarked(on);
        self.views.header().set_bookmarked(on);
    }
}
