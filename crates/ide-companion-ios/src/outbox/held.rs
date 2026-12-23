//! The outbox as this run holds it: the prompts read, the writes under way and what the deliverer knows.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashSet;

use dispatch2::{DispatchQueue, DispatchRetained};
use ide_companion::deliver::{Deliverer, Delivery};
use objc2::MainThreadMarker;
use splat_i18n::t;

use super::{Entry, Full, Outbox, Writes};

/// Work that waits on the main thread for the outbox's file: `true` once it was read, `false` where it could not be.
pub(crate) type Ready = Box<dyn FnOnce(MainThreadMarker, bool)>;

/// Hears on the main thread whether a prompt was kept.
pub(crate) type Kept = Box<dyn FnOnce(MainThreadMarker, Result<(), Unkept>)>;

/// Prompt `id`, whose write has not landed yet, in place of `replaced`, and who hears of it.
pub(crate) struct Added {
    pub(crate) id: String,
    pub(crate) replaced: Option<Entry>,
    pub(crate) done: Kept,
}

/// The outbox of this run, which [`crate::context`] keeps.
#[derive(Default)]
pub(crate) struct Store {
    /// `None` until the file was read; it stays so while the file cannot be read, so nothing overwrites it.
    pub(crate) outbox: RefCell<Option<Outbox>>,
    /// A read of the file is under way, and what waits for it.
    pub(crate) loading: Cell<bool>,
    pub(crate) waiting: RefCell<Vec<Ready>>,
    /// The prompts added whose write has not landed yet, which do not go before it has.
    pub(crate) unconfirmed: RefCell<HashSet<String>>,
    pub(crate) writes: RefCell<Writes<Added>>,
    /// Reads and writes the file one after another, off the main thread.
    queue: OnceCell<DispatchRetained<DispatchQueue>>,
    pub(crate) deliveries: Deliveries,
    /// Whether the iCloud account is the one these prompts were written for.
    pub(crate) account: crate::icloud_account::Watch,
}

impl Store {
    pub(crate) fn queue(&self) -> &DispatchQueue {
        self.queue.get_or_init(|| DispatchQueue::new("companion-outbox", None))
    }
}

/// Why a prompt did not go into the outbox, so it is not on its way (E413).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unkept {
    Full,
    Unreadable,
    Unwritten,
}

impl Unkept {
    pub(crate) fn reason(self) -> &'static str {
        match self {
            Unkept::Full => t("Zu viele Prompts warten auf das Senden."),
            Unkept::Unreadable => t("Die wartenden Prompts ließen sich nicht lesen."),
            Unkept::Unwritten => t("Der Prompt ließ sich nicht speichern."),
        }
    }
}

impl From<Full> for Unkept {
    fn from(_: Full) -> Unkept {
        Unkept::Full
    }
}

/// What the Mac answered to a prompt the deliverer sent.
pub(crate) type Outcome = Delivery;

/// Hears of each answer while it says it still listens.
pub(crate) type Watcher = Box<dyn Fn(&str, &Outcome) -> bool>;

#[derive(Default)]
pub(crate) struct Deliveries {
    /// Which prompts go, rest and when they go again; `ide_companion`'s, so a test drives it on the Mac (E423).
    pub(crate) deliverer: RefCell<Deliverer>,
    pub(crate) watchers: RefCell<Vec<Watcher>>,
    /// The network path is watched.
    pub(crate) watching: Cell<bool>,
    /// The servers that answered directly last, by their records.
    pub(crate) servers: RefCell<HashSet<String>>,
    /// The sessions were listed in this run, so a prompt to a server tab has its session's current id.
    listed: Cell<bool>,
    /// Prompts no longer wait for the first try of a server that may take them directly.
    pub(crate) decided: Cell<bool>,
    /// A look at the prompts iCloud may not take yet is due.
    pub(crate) looking: Cell<bool>,
}

impl Deliveries {
    /// Notes that the sessions were listed; whether they were before in this run.
    pub(crate) fn listed(&self) -> bool {
        self.listed.replace(true)
    }

    pub(crate) fn was_listed(&self) -> bool {
        self.listed.get()
    }
}
