//! What the app writes down of its windows and settings: whether a record waits or a launch still puts windows back,
//! the settings sync, the watcher of the data folder and the looks at what the iPhones lack.

use ide_ui_common::reading::Reading;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::mpsc;

use ide_core::lane::InOrder;
use ide_grant::{Asked, Way};
use ide_project::Watcher;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::{NSFileCoordinator, NSFilePresenter};

/// Where writing down the record stands.
pub(crate) struct Saving {
    pub(crate) write_pending: Cell<bool>,
    pub(crate) quitting: Cell<bool>,
    /// Whether a launch is still putting workspaces back, before which the record of the last run stays.
    pub(crate) restoring: Cell<bool>,
    pub(crate) writes: InOrder,
}

impl Default for Saving {
    fn default() -> Saving {
        Saving {
            write_pending: Cell::default(),
            quitting: Cell::default(),
            restoring: Cell::default(),
            writes: InOrder::new(&ide_core::lane::UPKEEP),
        }
    }
}

impl Saving {
    /// Whether the app quits, after which nothing more is written down.
    pub(crate) fn is_quitting(&self) -> bool {
        self.quitting.get()
    }

    pub(crate) fn set_restoring(&self, restoring: bool) {
        self.restoring.set(restoring);
    }

    /// Runs `write` on the upkeep lane after the writes given before it, later when the lane is full and never here;
    /// a failure is reported as `what`. A quit waits for [`Saving::all_written`].
    pub(crate) fn write_soon(&self, what: &'static str, write: impl FnOnce() -> std::io::Result<()> + Send + 'static) {
        self.writes.run(move || written(what, ide_core::lane::contained(write)));
    }

    /// Answers once every write given so far is done.
    pub(crate) fn all_written(&self) -> mpsc::Receiver<()> {
        let (done, written) = mpsc::channel();
        self.writes.run(move || {
            let _ = done.send(());
        });
        written
    }
}

fn written(what: &str, result: Option<std::io::Result<()>>) {
    match result {
        Some(Ok(())) => {}
        Some(Err(error)) => ide_core::diag::report(what, error),
        None => ide_core::diag::report(what, "the write panicked"),
    }
}

/// What the sync does now, as the settings show it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum SyncStatus {
    #[default]
    Off,
    /// iCloud Drive is off on this Mac.
    NoICloud,
    Running,
    /// Another Mac runs a newer version of the app, whose files this one leaves out.
    Paused,
    /// A settings file of this Mac cannot be read, with why; what it holds stays out until it can.
    Waits(String),
    /// The folder could not be read or written, with why.
    Failed(String),
}

/// The sync's state in the app.
#[derive(Default)]
pub(crate) struct SettingsSync {
    pub(crate) status: RefCell<SyncStatus>,
    pub(crate) watched: RefCell<Option<SyncedFolder>>,
    pub(crate) rounds: RefCell<super::rounds::Rounds>,
    /// `keybindings.json` cannot be read, which the user heard.
    pub(crate) shortcuts_unreadable: Cell<bool>,
}

/// The folder the settings sync uses now and the presenter that hears of changes in it, which goes with it.
pub(crate) struct SyncedFolder {
    pub(crate) folder: PathBuf,
    pub(crate) presenter: Retained<ProtocolObject<dyn NSFilePresenter>>,
}

impl Drop for SyncedFolder {
    fn drop(&mut self) {
        NSFileCoordinator::removeFilePresenter(&self.presenter);
    }
}

/// The watcher of the data folder, while it runs.
#[derive(Default)]
pub(crate) struct DataWatch {
    pub(crate) running: RefCell<Option<(Watcher, ide_core::settings::Watched)>>,
}

/// The servers this Mac is connected to and the look at what the iPhones lack there.
#[derive(Default)]
pub(crate) struct Looks {
    pub(crate) ways: RefCell<Vec<Way>>,
    /// The look that runs; something that changes meanwhile makes another one follow.
    pub(crate) looking: RefCell<Reading<()>>,
    /// The next look by the clock is due.
    pub(crate) timed: Cell<bool>,
    /// The user is being asked about an iPhone.
    pub(crate) asking: Cell<bool>,
    /// The iPhones the user is still to be asked about, one after the other.
    pub(crate) pending: RefCell<Vec<Asked>>,
}
