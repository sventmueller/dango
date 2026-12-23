//! The kept workspaces behind their lock: each change saved to the file and told to who listens.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ide_core::LockRepairing;

use crate::kept::{Kept, Workspace};
use crate::starting::Starting;
use crate::trust::{OnDisk, Trust};
use crate::{entries, state_file};

/// What a lock of the kept workspaces names after a panic; each change leaves whole entries behind, so the data
/// stays sound as it is.
pub const KEPT_LOCK: &str = "the server's workspaces";

/// Called with the new revision once the list changed.
type Listener = Arc<dyn Fn(u64) + Send + Sync>;

/// Called with a workspace's id and the new revision of its tabs once they changed.
type TabsListener = Arc<dyn Fn(&str, u64) + Send + Sync>;

/// The kept workspaces and the file they are kept in.
pub struct Tabs {
    pub(crate) kept: Mutex<Kept>,
    file: Mutex<Option<PathBuf>>,
    trust: Mutex<Arc<dyn Trust>>,
    listener: Mutex<Option<Listener>>,
    tabs_listener: Mutex<Option<TabsListener>>,
    starting: Starting,
    /// A save failed, so the next change saves even when it changes nothing itself.
    unsaved: AtomicBool,
}

/// Why a change was not kept: the state file could not be written.
#[derive(Debug)]
pub struct Unsaved(pub std::io::Error);

impl std::fmt::Display for Unsaved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the server could not keep the change: {}", self.0)
    }
}

/// Why a change of the list was not made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// No workspace of the list has the id.
    Unknown,
    /// The list moved past the revision the client saw; it is at this one.
    Stale(u64),
    /// Refused, with why in the user's words.
    Refused(String),
}

impl Default for Tabs {
    fn default() -> Tabs {
        Tabs {
            kept: Mutex::new(Kept {
                sessions: state_file::session_floor(),
                ..Kept::default()
            }),
            file: Mutex::default(),
            trust: Mutex::new(Arc::new(OnDisk)),
            listener: Mutex::default(),
            tabs_listener: Mutex::default(),
            starting: Starting::default(),
            unsaved: AtomicBool::new(false),
        }
    }
}

impl Tabs {
    /// Keeps the workspaces in `file` from now on, starting with what it holds; a file that exists but cannot be read
    /// is left alone, and this run keeps nothing.
    pub fn keep_in(&self, file: PathBuf) {
        let loaded = state_file::read(&file);
        let mut read = loaded.kept;
        after_restart(&mut read);
        *self.kept.lock_repairing(KEPT_LOCK, |_| {}) = read;
        *self.file.lock_repairing(KEPT_LOCK, |_| {}) = loaded.writable.then_some(file);
        let kept = self.kept.lock_repairing(KEPT_LOCK, |_| {}).clone();
        if let Err(error) = self.save(&kept) {
            ide_core::diag::report("server", format!("the workspaces were not kept: {error}"));
        }
    }

    /// Answers trust questions from `trust` from now on, for tests.
    #[cfg(any(test, feature = "testing"))]
    pub fn use_trust(&self, trust: Arc<dyn Trust>) {
        *self.trust.lock_repairing(KEPT_LOCK, |_| {}) = trust;
    }

    /// The workspaces as they stand, those of the list with the trust their folders have now.
    pub fn kept(&self) -> Kept {
        let mut kept = self.kept.lock_repairing(KEPT_LOCK, |_| {}).clone();
        let trust = self.trust();
        for workspace in &mut kept.workspaces {
            if workspace.owned() {
                workspace.trusted = trust.is_trusted(&workspace.folder);
            } else if workspace.live.is_none() && workspace.remote.is_none() {
                // No client says what the user trusts there, as for the folder of a thread opened beside the list.
                workspace.trusted |= trust.is_trusted(&workspace.folder);
            }
        }
        kept
    }

    /// Whether the user trusts `folder`, which may be on no list.
    pub fn trusts(&self, folder: &Path) -> bool {
        self.trust().is_trusted(folder)
    }

    /// Hears the new revision whenever the list changes.
    pub fn on_list_changed(&self, listener: impl Fn(u64) + Send + Sync + 'static) {
        *self.listener.lock_repairing(KEPT_LOCK, |_| {}) = Some(Arc::new(listener));
    }

    /// Hears a workspace's id and the new revision of its tabs whenever they change.
    pub fn on_tabs_changed(&self, listener: impl Fn(&str, u64) + Send + Sync + 'static) {
        *self.tabs_listener.lock_repairing(KEPT_LOCK, |_| {}) = Some(Arc::new(listener));
    }

    /// The tabs whose start runs.
    pub fn starting(&self) -> &Starting {
        &self.starting
    }

    pub(crate) fn trust(&self) -> Arc<dyn Trust> {
        Arc::clone(&self.trust.lock_repairing(KEPT_LOCK, |_| {}))
    }

    /// Changes the kept workspaces, saves them when they changed, and tells the listeners; a change that could not be
    /// saved stays in memory and is saved with the next one. For what the server finds rather than what a client asks.
    pub(crate) fn change<T>(&self, change: impl FnOnce(&mut Kept) -> T) -> T {
        self.apply(false, change).0
    }

    /// Changes the kept workspaces as a client asked, and only once that is saved: a change that could not be saved is
    /// taken back and refused, so no client hears of a change a restart would lose.
    pub(crate) fn commit<T>(&self, change: impl FnOnce(&mut Kept) -> Result<T, Refusal>) -> Result<T, Refusal> {
        match self.apply(true, change) {
            (result, Ok(())) => result,
            (Err(refusal), Err(_)) => Err(refusal),
            (Ok(_), Err(unsaved)) => Err(Refusal::Refused(unsaved.to_string())),
        }
    }

    fn apply<T>(&self, roll_back: bool, change: impl FnOnce(&mut Kept) -> T) -> (T, Result<(), Unsaved>) {
        let (result, revision, tabs) = {
            let mut kept = self.kept.lock_repairing(KEPT_LOCK, |_| {});
            let before = kept.clone();
            let result = change(&mut kept);
            let trust = self.trust();
            for workspace in kept.workspaces.iter_mut().filter(|w| w.owned()) {
                workspace.trusted = trust.is_trusted(&workspace.folder);
            }
            let listed = entries::listed(&kept) != entries::listed(&before);
            if listed {
                kept.revision += 1;
            }
            let tabs = entries::count_changes(&before, &mut kept);
            if *kept != before || self.unsaved.load(Ordering::Relaxed) {
                if let Err(unsaved) = self.save(&kept) {
                    ide_core::diag::report("server", unsaved.to_string());
                    self.unsaved.store(true, Ordering::Relaxed);
                    if roll_back {
                        *kept = before;
                        return (result, Err(unsaved));
                    }
                } else {
                    self.unsaved.store(false, Ordering::Relaxed);
                }
            }
            (result, listed.then_some(kept.revision), tabs)
        };
        if let Some(revision) = revision {
            let listener = self.listener.lock_repairing(KEPT_LOCK, |_| {}).clone();
            if let Some(listener) = listener {
                listener(revision);
            }
        }
        let listener = self.tabs_listener.lock_repairing(KEPT_LOCK, |_| {}).clone();
        if let Some(listener) = listener {
            for (workspace, revision) in tabs {
                listener(&workspace, revision);
            }
        }
        (result, Ok(()))
    }

    fn save(&self, kept: &Kept) -> Result<(), Unsaved> {
        let Some(file) = self.file.lock_repairing(KEPT_LOCK, |_| {}).clone() else {
            return Ok(());
        };
        state_file::write(&file, kept).map_err(Unsaved)
    }

    /// Remembers that the server gave an agent session the number `session`.
    pub fn numbered(&self, session: u64) {
        self.change(|kept| kept.sessions = kept.sessions.max(session));
    }

    /// Remembers `mode` as the one new sessions of `agent` start in.
    pub fn remember_mode(&self, agent: &str, mode: &str) {
        self.change(|kept| {
            kept.modes.insert(agent.to_owned(), mode.to_owned());
        });
    }
}

/// Forgets the sessions of an earlier run of the server, which ended with it: a tab keeps the conversation a client
/// resumes, and the server's own tabs stay to be started again (E436).
fn after_restart(kept: &mut Kept) {
    for workspace in &mut kept.workspaces {
        for tab in &mut workspace.tabs {
            tab.session = None;
            tab.stopped |= tab.kept();
        }
    }
    kept.workspaces.retain(Workspace::stays);
}
