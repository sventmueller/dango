//! What the companion keeps in the app: its link to iCloud, what it last wrote and what its parts keep.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::rc::Rc;
use std::time::Instant;

use ide_cloud::{InstanceSlot, Value};

use crate::alerts::Alerts;
use crate::held::{Commands, Live, Notices};
use crate::settle::Settle;
use crate::store::Store;
use crate::threads::Threads;

/// What the Mac last wrote and whether a write is due; the app keeps one and hands it out through [`crate::host::StateHost::state`].
#[derive(Default)]
pub struct State {
    /// The link, `None` in a build without the iCloud entitlements, which may not touch CloudKit.
    pub(crate) link: OnceCell<Link>,
    pub(crate) opening: Cell<bool>,
    pub(crate) run_id: OnceCell<u64>,
    /// Whether the user turned the link on, as the settings said last.
    pub(crate) enabled: Cell<bool>,
    pub(crate) settle: Settle,
    pub(crate) last: RefCell<String>,
    pub(crate) due: Cell<Option<Instant>>,
    pub(crate) writing: Cell<bool>,
    pub(crate) dirty: Cell<bool>,
    pub(crate) remove: Cell<bool>,
    pub(crate) threads: Threads,
    pub(crate) commands: Commands,
    /// The notifications sent lately, which both the threads and the notices count (E275).
    pub(crate) alerts: RefCell<Alerts>,
    pub(crate) live: Live,
    pub(crate) notices: Notices,
    /// What the user set, whether or not this build may use iCloud, which the app's server follows.
    pub(crate) wanted: Cell<bool>,
    /// The app's server writes to iCloud in this app's place, which then writes nothing there itself.
    pub(crate) bridged: Cell<bool>,
    /// The app's server connected and did not say yet whether it writes to iCloud, so this app holds still.
    pub(crate) unsure: Cell<bool>,
    /// Takes what the app tells its server about its windows, while one is connected.
    pub(crate) reporter: RefCell<Option<Reporter>>,
    /// What [`crate::report::modes_now`] gave as of the last report, so a tab's new mode goes to the server at once.
    pub(crate) modes_reported: Cell<u64>,
    /// Counts the times a server went away and came back, so a takeover after the grace runs only for the last.
    pub(crate) gone: Cell<u64>,
}

/// What takes this app's reports for its server.
pub type Reporter = Rc<dyn Fn(ide_companion::Report)>;

pub(crate) struct Link {
    pub(crate) cloud: Store,
    /// Keeps the instance number reserved until the process exits.
    pub(crate) _slot: InstanceSlot,
    pub(crate) record: String,
    /// Its name as the iPhone lists it.
    pub(crate) mac: String,
    /// What its workspace ids start with, to keep them apart from other instances'.
    pub(crate) prefix: String,
}

impl State {
    /// Window and tab numbers are local to a run. Keep old commands from matching a reused number.
    pub(crate) fn run_id(&self) -> u64 {
        *self
            .run_id
            .get_or_init(|| RandomState::new().hash_one(std::process::id()))
    }

    pub(crate) fn link(&self) -> Option<&Link> {
        if !writes(self.enabled.get(), self.bridged.get() || self.unsure.get()) {
            return None;
        }
        self.link.get()
    }

    /// What this Mac's workspace ids start with, once the link is open.
    pub fn prefix(&self) -> Option<String> {
        self.link().map(|link| link.prefix.clone())
    }
}

/// Whether this app writes to iCloud itself: only with the link on and while its server does not write in its place,
/// so there is exactly one writer.
pub(crate) fn writes(enabled: bool, bridged: bool) -> bool {
    enabled && !bridged
}

/// `text` as a field the iPhone reads, in its encrypted twin once an iPhone wrote there (E272).
pub(crate) fn private(cx: &State, text: String) -> Value {
    Value::Private {
        text,
        sealed: cx.commands.sealed.get(),
    }
}
