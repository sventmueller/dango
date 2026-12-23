//! What the app keeps beside its windows: its memory's account, the updates that wait, its health and what it was
//! handed to open before launch ended.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use ide_core::memory::held::Ledger;
use ide_core::memory::pressure::{self, Unseen};
use ide_health::liveness::Heartbeat;
use ide_process::Subscription;
use ide_ui_agent::AgentKey;
use ide_ui_common::defer::{Key, Queue};
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workspace_host::WindowId;

/// The account, the tabs out of view and the system's pressure source, in the app context.
#[derive(Default)]
pub(crate) struct Memory {
    pub(crate) ledger: Cell<Ledger>,
    pub(crate) editors: RefCell<Unseen<EditorSerial>>,
    pub(crate) agents: RefCell<Unseen<AgentKey>>,
    pub(crate) workspaces: RefCell<Unseen<WindowId>>,
    pub(crate) watch: RefCell<Option<pressure::Watch>>,
}

/// An update that may wait.
pub(crate) type Job = Box<dyn FnOnce()>;

/// The updates waiting, in the app context.
#[derive(Default)]
pub(crate) struct Deferred {
    pub(crate) queue: RefCell<Queue<Key, Job>>,
    /// The input an action marked last, which an event sent straight to a window leaves out of `currentEvent`.
    pub(crate) marked: Cell<Option<Instant>>,
}

/// What the app context keeps of the app's health.
#[derive(Default)]
pub(crate) struct Health {
    pub(crate) heartbeat: Arc<Heartbeat>,
    /// Whether the verbose log is on, as the settings say; the supervisor's listener reads it on other threads.
    pub(crate) verbose: Arc<AtomicBool>,
    pub(crate) lifecycle: RefCell<Option<Subscription>>,
}

/// The pages the self-test asked for, which it records instead of starting a browser.
#[derive(Default)]
pub(crate) struct Opened(pub(crate) RefCell<Vec<String>>);

/// What macOS handed over to open before the launch was done, opened once the session is back.
#[derive(Default)]
pub(crate) struct EarlyOpens {
    pub(crate) launched: Cell<bool>,
    pub(crate) paths: RefCell<Vec<PathBuf>>,
}
