//! The thread index, the bookmarks and the folders' past sessions on disk, the changes to them that wait to be written,
//! and what of them is kept for the main thread.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, SystemTime};

use ide_core::lane::{Answer, READS};
use ide_thread::{IndexEntry, ThreadId, ThreadIndex};
use ide_ui_common::reading::{Ended, Reading, Ticket};

use crate::{Agent, Resume};

/// How many past sessions of a folder are kept.
pub(crate) const KEPT: usize = 500;

/// A change to the index or the bookmarks.
pub(crate) enum Change {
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

    pub(crate) fn thread(&self) -> Option<&ThreadId> {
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
pub(crate) fn touched(changes: &[Change], known: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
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
pub(crate) struct Store {
    /// Changes made while the ones before are still being written.
    pub(crate) waiting: RefCell<Vec<Change>>,
    pub(crate) writing: Cell<bool>,
    /// Batches sent to the upkeep lane and not written yet, which quitting waits for.
    pub(crate) unwritten: Arc<AtomicUsize>,
    pub(crate) writes: std::cell::OnceCell<ide_core::lane::InOrder>,
    pub(crate) bookmarks: RefCell<Option<BTreeSet<String>>>,
    /// The past sessions of each folder, newest first, as read last.
    pub(crate) past: RefCell<HashMap<PathBuf, Vec<(Resume, SystemTime)>>>,
    /// The readings of the folders' sessions.
    pub(crate) reading: RefCell<HashMap<PathBuf, Reading<()>>>,
}

impl Store {
    /// Notes that the past sessions of `cwd` are to be read: the reading that starts now, or `None` where one runs,
    /// after which they are read once more.
    pub(crate) fn begin_past(&self, cwd: &Path) -> Option<Ticket<()>> {
        self.reading.borrow_mut().entry(cwd.to_path_buf()).or_default().begin()
    }

    /// Takes the end of the reading `ticket` of `cwd` with what it found; whether to read again.
    pub(crate) fn past_read(&self, cwd: &Path, ticket: &Ticket<()>, found: Option<Vec<(Resume, SystemTime)>>) -> bool {
        let ended = (self.reading.borrow_mut().get_mut(cwd)).map_or(Ended::Stale, |reading| reading.end(ticket));
        let Ended::Current { again } = ended else {
            return false;
        };
        if let Some(found) = found {
            self.past.borrow_mut().insert(cwd.to_path_buf(), found);
        }
        again
    }
}

/// A past session and the agent that ran it.
pub type PastSession = (Agent, Resume);

/// The session `session` of the folder `root` and the agent that ran it: the agent its thread names, else Claude, whose
/// sessions started in a terminal have no thread. Reads the disk.
pub fn past_session(root: &Path, session: &str) -> Option<PastSession> {
    ide_core::main_guard::blocking("looking for a past session");
    let index = ThreadIndex::open(&ThreadIndex::default_dir());
    let resume = find_past_session(&index, root, session)?;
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

/// The sessions of `cwd` that can be resumed, newest first: the index's, then — experimental — those the CLI saved
/// from a terminal, then the folder's Codex threads. Reads the disk; the main thread takes `past_sessions_cached`.
pub(crate) fn past_sessions(cwd: &Path, limit: usize) -> Vec<(Resume, SystemTime)> {
    ide_session::history::past_sessions(&environment(), cwd, limit)
}

/// The session `session` of `cwd` as `past_sessions` lists it, read without listing the others.
pub(crate) fn find_past_session(index: &ThreadIndex, cwd: &Path, session: &str) -> Option<Resume> {
    ide_session::history::find_past_session(index, &environment(), cwd, session)
}

/// The login shell's environment as far as it is known, which names the CLI's configuration folder.
pub(crate) fn environment() -> Vec<(String, String)> {
    ide_ui_common::workspace_host::environment(std::time::Duration::ZERO)
}

/// What the panel lists besides the open tabs, as read from the disk.
pub(crate) struct Lists {
    pub(crate) index: ThreadIndex,
    pub(crate) archived: bool,
    pub(crate) terminal: Vec<ide_session::history::PastSession>,
    /// The Codex threads of the folder the running Codex last named.
    pub(crate) codex: Vec<(Resume, SystemTime)>,
    pub(crate) bookmarks: BTreeSet<String>,
}

impl Lists {
    pub(crate) fn read(root: &Path, archived: bool) -> Lists {
        Lists {
            index: ThreadIndex::open(&ThreadIndex::default_dir()),
            archived,
            terminal: if archived {
                Vec::new()
            } else {
                ide_session::history::cli_sessions(&environment(), root)
            },
            codex: if archived {
                Vec::new()
            } else {
                ide_session::history::codex_threads(root)
            },
            bookmarks: bookmarks(),
        }
    }
}

/// Writes `changes` in their order; the bookmarks after them, if any of them read or wrote those.
pub(crate) fn apply(changes: Vec<Change>) -> Option<BTreeSet<String>> {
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
                if let Err(error) = index_of(&mut index).record_entry(entry, subscription) {
                    ide_core::diag::report("recording a session", error);
                }
            }
            Change::Rename(id, title) => {
                if let Err(error) = index_of(&mut index).rename(&id, &title) {
                    ide_core::diag::report("renaming a session", error);
                }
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
                if let Err(error) = index_of(&mut index).remove(&id) {
                    ide_core::diag::report("removing a session", error);
                }
            }
            Change::Bookmark(id, on) => {
                let marks = marks.get_or_insert_with(bookmarks);
                if on {
                    marks.insert(id.as_str().to_string());
                } else {
                    marks.remove(id.as_str());
                }
                if let Err(error) = write_bookmarks(marks) {
                    ide_core::diag::report("bookmarks", error);
                }
            }
            Change::ReadBookmarks => {
                marks.get_or_insert_with(bookmarks);
            }
        }
    }
    marks
}

/// The index opened once for a batch.
fn index_of(index: &mut Option<ThreadIndex>) -> &mut ThreadIndex {
    index.get_or_insert_with(|| ThreadIndex::open(&ThreadIndex::default_dir()))
}

fn bookmarks_file() -> std::path::PathBuf {
    ThreadIndex::default_dir().join("bookmarks.json")
}

fn bookmarks() -> BTreeSet<String> {
    bookmarks_in(&bookmarks_file())
}

fn bookmarks_in(file: &Path) -> BTreeSet<String> {
    ide_core::atomic_write::read_json(file)
        .unwrap_or_else(|error| {
            ide_core::diag::report("reading the bookmarks", error);
            None
        })
        .unwrap_or_default()
}

fn write_bookmarks(marks: &BTreeSet<String>) -> std::io::Result<()> {
    write_bookmarks_to(&bookmarks_file(), marks)
}

/// Writes `marks` as the bookmarks in `file`, unless `file` holds something it could not read as bookmarks.
fn write_bookmarks_to(file: &Path, marks: &BTreeSet<String>) -> std::io::Result<()> {
    ide_core::atomic_write::read_json::<BTreeSet<String>>(file)?;
    ide_core::atomic_write::write(file, &serde_json::to_vec(marks).unwrap_or_default())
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

    #[test]
    fn a_past_session_goes_on_with_the_agent_that_ran_it_else_with_claude() {
        let dir = ide_core::testing::scratch("past-agent");
        let mut index = ThreadIndex::open(dir.path());
        let thread = ide_thread::Thread::new(ThreadId::from("t1"), "antigravity-acp", Path::new("/a"));
        index.upsert(IndexEntry::of(&thread, SystemTime::UNIX_EPOCH)).unwrap();
        let agent = |thread: Option<&str>, named: Option<&str>| {
            let resume = Resume {
                session: "s1".into(),
                thread: thread.map(ThreadId::from),
                title: None,
                transcript: None,
                agent: named.map(str::to_string),
            };
            Agent::of_thread(&agent_id_of(&index, &resume)).id().to_string()
        };
        assert_eq!(agent(Some("t1"), None), "antigravity-acp");
        assert_eq!(agent(None, Some("antigravity-acp")), "antigravity-acp");
        assert_eq!(agent(None, None), ide_session::agents::CLAUDE, "started in a terminal");
    }

    #[test]
    fn a_folder_asked_for_while_it_is_read_is_read_once_more() {
        let store = Store::default();
        let folder = Path::new("/a");
        let first = store.begin_past(folder).expect("nothing is read yet");
        assert!(store.begin_past(folder).is_none(), "one reading at a time");
        assert!(
            store.begin_past(Path::new("/b")).is_some(),
            "another folder does not wait"
        );
        assert!(store.past_read(folder, &first, Some(Vec::new())));
        let second = store.begin_past(folder).expect("the first one ended");
        assert!(
            !store.past_read(folder, &second, None),
            "a reading that could not start asks for none"
        );
        assert!(store.past.borrow().contains_key(folder), "what was read before stays");
        assert!(store.begin_past(folder).is_some());
    }

    #[test]
    fn bookmarks_replace_the_file_whole_and_leave_no_scratch_file() {
        let dir = ide_core::testing::scratch("bookmarks");
        let file = dir.path().join("threads").join("bookmarks.json");
        let first: BTreeSet<String> = ["a".to_string(), "b".to_string()].into();
        write_bookmarks_to(&file, &first).unwrap();
        assert_eq!(bookmarks_in(&file), first);
        let second: BTreeSet<String> = ["c".to_string()].into();
        write_bookmarks_to(&file, &second).unwrap();
        assert_eq!(bookmarks_in(&file), second);
        let names: Vec<_> = std::fs::read_dir(file.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["bookmarks.json"]);
    }

    #[test]
    fn bookmarks_that_do_not_parse_are_kept_and_never_written_over() {
        let dir = ide_core::testing::scratch("bookmarks-damaged");
        let file = dir.path().join("bookmarks.json");
        std::fs::write(&file, b"{\"newer\": true}").unwrap();
        assert!(bookmarks_in(&file).is_empty());
        let marks: BTreeSet<String> = ["a".to_string()].into();
        assert!(write_bookmarks_to(&file, &marks).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"{\"newer\": true}");
        assert_eq!(
            std::fs::read(ide_core::atomic_write::bad_copy(&file)).unwrap(),
            b"{\"newer\": true}"
        );
    }
}
