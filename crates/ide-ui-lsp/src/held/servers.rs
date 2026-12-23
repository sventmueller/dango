//! The servers of every window's folder and how each fares.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_lsp::{Cancel, Event, Language, NotFound, Server, ServerConfig};

use crate::lease::Hold;

/// Hears of the servers that run, for the parts that follow them.
pub(crate) trait Follow: Sync {
    /// The server of slot `id` of the window of `folder` reported `event`.
    fn reported(&self, folder: PathBuf, id: u64, event: Event);
    /// The search for the server of slot `id` of the window of `folder` ended with `found`.
    fn found(&self, folder: &Path, id: u64, found: Result<ServerConfig, NotFound>);
}

pub(crate) type Follower = &'static dyn Follow;

/// A server for one language and project root, or what keeps it from running.
pub(crate) enum State {
    /// Looking for the server; the cancel stops the folder's direnv or mise this runs (E376).
    Finding(Cancel),
    Running(Server),
    Missing(NotFound),
    Installing(Cancel, String),
    Failed(String),
}

pub(crate) struct Slot {
    pub(crate) id: u64,
    pub(crate) language: Language,
    pub(crate) root: PathBuf,
    pub(crate) state: RefCell<State>,
    /// Work the server reports, such as indexing, by its token: its title and the text shown for it.
    pub(crate) progress: RefCell<BTreeMap<String, (String, String)>>,
    /// When the server last reported progress, for the self-test to tell when it settled.
    #[cfg(feature = "selftest")]
    pub(crate) progress_at: std::cell::Cell<Option<std::time::Instant>>,
    /// The last message the server asked to show.
    pub(crate) message: RefCell<Option<String>>,
    /// When editors and the project symbol search last let go of the slot.
    pub(crate) hold: Cell<Hold>,
    /// Whether a look at the end of the slot is pending.
    pub(crate) timer: Cell<bool>,
}

/// The servers of one window's folder.
pub(crate) struct Workspace {
    pub(crate) root: PathBuf,
    pub(crate) slots: RefCell<Vec<Rc<Slot>>>,
}

/// The language server workspaces of every window and the id the next one gets.
pub(crate) struct Workspaces {
    pub(crate) workspaces: RefCell<Vec<Rc<Workspace>>>,
    pub(crate) next_id: Cell<u64>,
}

impl Default for Workspaces {
    fn default() -> Self {
        Workspaces {
            workspaces: RefCell::new(Vec::new()),
            next_id: Cell::new(1),
        }
    }
}
