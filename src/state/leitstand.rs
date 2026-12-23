//! What the app keeps of its orders: the runtime that runs them here, and where they run in servers instead.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use ide_core::explain::Explained;
use ide_factory_client::Calls;
use ide_leitstand::Leitstand;
use ide_server::Client;
use ide_server_sessions::Backoff;

/// The Leitstand's runtime in the app context, and where its orders run instead.
#[derive(Default)]
pub(crate) struct Runtime {
    pub(crate) leitstand: Leitstand,
    pub(crate) remote: Remote,
}

/// Whether the factory runs in the server, decided once per launch.
#[derive(Default)]
pub(crate) struct Remote {
    pub(crate) served: Cell<Option<bool>>,
    pub(crate) hosts: Hosts,
    pub(crate) calls: Calls,
}

/// What is known of the server of one machine.
pub(crate) enum Host {
    Connecting,
    /// Connected since then.
    Connected(Arc<Client>, Instant),
    /// The connection ended, and the next one waits for its pause.
    Pausing,
    /// None answered as of then, with the words where one did but is of another version.
    Missing(Instant, Option<Explained>),
}

/// The servers of the machines of remote workspaces, by the stand-ins folder of their connection.
#[derive(Default)]
pub(crate) struct Hosts {
    pub(crate) hosts: RefCell<HashMap<PathBuf, Host>>,
    /// The pauses before each machine whose connection ended is reached again.
    pub(crate) pauses: RefCell<HashMap<PathBuf, Backoff>>,
    /// The machines in the order they got their slot.
    pub(crate) slots: RefCell<Vec<PathBuf>>,
}
