//! The servers of every window's folder and how each fares.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_extensions::ExtensionId;
use ide_lsp::{Cancel, Event, Install, Language, NotFound, PackagedServer, Server, ServerConfig};

use crate::held::packaged::Extra;
use crate::lease::Hold;

/// Hears of the servers that run, for the parts that follow them.
pub(crate) trait Follow: Send + Sync {
    /// The server of slot `id` of the window of `folder` reported `event`.
    fn reported(&self, folder: PathBuf, id: u64, event: Event);
    /// The search for the server of slot `id` of the window of `folder` ended with `found`.
    fn found(&self, folder: &Path, id: u64, found: Result<ServerConfig, Absent>);
    /// The search for `server` of `extension` got as far as `status`; from any thread, as the next two.
    fn loading(&self, extension: ExtensionId, server: String, status: ide_extension_host::Status);
    /// An extension waits for the user's rights.
    fn asked(&self, request: ide_extension_host::Request);
    /// What `server` wants TypeScript's server of the window of `folder` to be told now, if anything.
    fn taught(&self, folder: PathBuf, server: Arc<PackagedServer>, extra: Option<Extra>);
    /// The servers of `extension` are to end.
    fn stopped(&self, extension: ExtensionId);
}

/// Why there is no server to start.
pub(crate) enum Absent {
    Missing(NotFound),
    /// The package it is from did not get it ready, for the reason given.
    Failed(String),
}

pub(crate) type Follower = Arc<dyn Follow>;

/// A server for one language and project root, or what keeps it from running.
pub(crate) enum State {
    /// Looking for the server; the cancel stops the folder's direnv or mise this runs.
    Finding(Cancel),
    Running(Server),
    Missing(NotFound),
    /// The one installation of it for every window runs; `Installs` knows how far it is.
    Installing(Install),
    /// It could not be installed, for the reason given.
    InstallFailed(Install, String),
    /// It could not be started, for the reason given.
    Failed(String),
}

/// How long a server that just started must report no work before what it began with counts as done; servers pause for
/// a moment between fetching, building and indexing.
const PAUSE: Duration = Duration::from_secs(1);

/// How far a server is with the work it begins with, such as indexing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Settling {
    #[default]
    Busy,
    /// It reports no work since then.
    Idle(Instant),
    /// It is done; what it reports later, such as checking after a save, keeps no request waiting.
    Done,
}

pub(crate) struct Slot {
    pub(crate) id: u64,
    pub(crate) language: Language,
    pub(crate) root: PathBuf,
    pub(crate) state: RefCell<State>,
    /// Work the server reports, such as indexing, by its token: its title and the text shown for it.
    pub(crate) progress: RefCell<BTreeMap<String, (String, String)>>,
    /// How far the server is with the work it began with, as the last look found it.
    pub(crate) settling: Cell<Settling>,
    /// When the server last reported progress, for the self-test to tell when it settled.
    #[cfg(feature = "selftest")]
    pub(crate) progress_at: std::cell::Cell<Option<std::time::Instant>>,
    /// The last message the server asked to show.
    pub(crate) message: RefCell<Option<String>>,
    /// When editors, the project symbol search and agents last let go of the slot.
    pub(crate) hold: Cell<Hold>,
    /// Whether a look at the end of the slot is pending.
    pub(crate) timer: Cell<bool>,
}

impl Slot {
    /// Whether the running server is done at `now` with the work it began with, which takes a second look after it fell
    /// idle.
    pub(crate) fn settled(&self, now: Instant) -> bool {
        let next = match self.settling.get() {
            Settling::Done => Settling::Done,
            _ if !self.progress.borrow().is_empty() => Settling::Busy,
            Settling::Busy => Settling::Idle(now),
            Settling::Idle(since) if now.saturating_duration_since(since) >= PAUSE => Settling::Done,
            idle => idle,
        };
        self.settling.set(next);
        next == Settling::Done
    }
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
