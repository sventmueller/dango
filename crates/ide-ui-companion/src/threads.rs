//! What the Mac last built and wrote of its agent threads, and how a thread's record is built on a worker thread, its
//! secrets masked, and gathered with others into one request.

mod batch;
mod build;
mod mask;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use ide_companion::ThreadView;

pub(crate) use batch::{Batch, Due};
pub(crate) use build::{Built, Job, Key, Wait, Write, build};
pub(crate) use mask::Masks;

use crate::awake::Awake;
use crate::settle::Settle;

/// What the Mac last wrote of the threads and whether a write is due.
#[derive(Default)]
pub(crate) struct Threads {
    pub(crate) settle: Settle,
    /// Holds App Nap off while an agent waits, until [`Threads::awake_until`].
    pub(crate) awake: Awake,
    pub(crate) awake_until: Cell<Option<Instant>>,
    /// What was last built and written of each session.
    pub(crate) written: RefCell<HashMap<String, Written>>,
    /// The sessions of the agent tabs the last round found open; a record built for another one is dropped.
    pub(crate) open: RefCell<HashSet<String>>,
    /// The sessions whose record a worker builds.
    pub(crate) building: RefCell<HashSet<String>>,
    /// The `Wait` records written, by name.
    pub(crate) waits: RefCell<HashSet<String>>,
    /// The `Wait` records being saved.
    pub(crate) sending: RefCell<HashSet<String>>,
    /// The `Wait` records held back beyond the notifications a minute (E275).
    pub(crate) held: RefCell<HashSet<String>>,
    /// The record of the notification that says how many more wait.
    pub(crate) summary: RefCell<Option<String>>,
    /// The records due for the iPhone, one request at a time (E278).
    pub(crate) batch: RefCell<Batch>,
    /// A request of the batch waits for its gap to pass.
    pub(crate) flushing: Cell<bool>,
}

/// What the Mac last built and wrote of a session's thread.
pub(crate) struct Written {
    /// The tab as it was when its record was built; `None` has the next round build it again.
    pub(crate) key: Option<Key>,
    /// The hash of the thread's JSON as built.
    pub(crate) hash: u64,
    /// The revision of the last write.
    pub(crate) revision: u64,
    /// The whole thread as last saved, with its revision.
    pub(crate) base: Option<(u64, Arc<ThreadView>)>,
    /// When the record was last written.
    pub(crate) at: Instant,
    /// A save of the record is under way.
    pub(crate) saving: bool,
    /// The agent still wrote a line when it was built.
    pub(crate) streaming: bool,
    pub(crate) waits: Vec<Wait>,
    /// The lines as last masked, which a build borrows.
    pub(crate) masks: Masks,
    /// An iPhone looked at it in the last round; one that starts to gets the whole thread, as the records may be gone.
    pub(crate) shown: bool,
}

impl Written {
    /// Has the next round build and write the whole thread again, keeping its notices.
    pub(crate) fn forget(&mut self) {
        self.key = None;
        self.base = None;
        self.hash = 0;
    }
}
