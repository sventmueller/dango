//! What the companion keeps in the app: its link to iCloud, what it last wrote and what its parts keep.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::rc::Rc;
use std::time::Instant;

use ide_cloud::{InstanceSlot, Value};
use ide_ui_common::back::Back;

use crate::alerts::Alerts;
use crate::held::{Commands, Live, Notices};
use crate::settle::Settle;
use crate::store::Store;
use crate::threads::Threads;
use crate::upload::Upload;
use crate::writer::Writer;

/// What the Mac last wrote and whether a write is due; the app keeps one.
#[derive(Default)]
pub struct State {
    /// The way back to this state, made once so that its last holder is the state itself.
    pub(crate) back: OnceCell<Back<State>>,
    /// The agents whose threads the iPhone shows.
    agents: Rc<ide_ui_agent::State>,
    /// The link, `None` in a build without the iCloud entitlements, which may not touch CloudKit.
    pub(crate) link: OnceCell<Link>,
    /// Whether an instance is being reserved for the link.
    pub(crate) opening: Cell<bool>,
    pub(crate) run_id: OnceCell<u64>,
    /// Whether the user turned the link on, as the settings said last.
    pub(crate) enabled: Cell<bool>,
    pub(crate) settle: Settle,
    pub(crate) last: RefCell<String>,
    /// When the record is written again though nothing changed; `None` has the next look write it.
    pub(crate) due: Cell<Option<Instant>>,
    pub(crate) upload: RefCell<Upload>,
    /// Whether the disk notes that the record is to go; `None` while nobody knows, as after a write that failed.
    pub(crate) noted_removal: Cell<Option<bool>>,
    pub(crate) threads: Threads,
    pub(crate) commands: Commands,
    /// The notifications sent lately, which both the threads and the notices count.
    pub(crate) alerts: RefCell<Alerts>,
    pub(crate) live: Live,
    pub(crate) notices: Notices,
    /// What the user set, whether or not this build may use iCloud, which the app's server follows.
    pub(crate) wanted: Cell<bool>,
    pub(crate) writer: RefCell<Writer>,
    /// Takes what the app tells its server about its windows, while one is connected.
    pub(crate) reporter: RefCell<Option<Reporter>>,
    /// What [`crate::report::modes_now`] gave as of the last report, so a tab's new mode goes to the server at once.
    pub(crate) modes_reported: Cell<u64>,
}

/// What takes this app's reports for its server.
pub type Reporter = Rc<dyn Fn(ide_companion::Report)>;

pub(crate) struct Link {
    pub(crate) cloud: Store,
    /// Keeps the instance number reserved until the process exits.
    pub(crate) _slot: InstanceSlot,
    pub(crate) record: String,
    /// The file that notes a removal still owed.
    pub(crate) removal: std::path::PathBuf,
    /// Its name as the iPhone lists it.
    pub(crate) mac: String,
    /// What its workspace ids start with, to keep them apart from other instances'.
    pub(crate) prefix: String,
}

impl State {
    /// The app's agents, which the companion holds so that both always mean the same ones.
    pub fn agents(&self) -> &Rc<ide_ui_agent::State> {
        &self.agents
    }

    /// Window and tab numbers are local to a run. Keep old commands from matching a reused number.
    pub(crate) fn run_id(&self) -> u64 {
        *self
            .run_id
            .get_or_init(|| RandomState::new().hash_one(std::process::id()))
    }

    /// The link while this app writes to iCloud itself.
    pub(crate) fn link(&self) -> Option<&Link> {
        let writes = self.enabled.get() && self.writer.borrow().is_app();
        self.link.get().filter(|_| writes)
    }

    /// What this Mac's workspace ids start with, once the link is open.
    pub fn prefix(&self) -> Option<String> {
        self.link().map(|link| link.prefix.clone())
    }
}

/// `text` as a field the iPhone reads, in its encrypted twin once an iPhone wrote there.
pub(crate) fn private(cx: &State, text: String) -> Value {
    Value::Private {
        text,
        sealed: cx.commands.sealed.get(),
    }
}
