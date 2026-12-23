//! What the client keeps of one language server: how it is started, its process and connection, what it offers and the
//! documents it was told of, behind one lock; and what it reports.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Instant;

use ide_core::LockRepairing;
use ide_process::tail::Tail;
use ide_process::{ProcessId, Supervisor};
use lsp_types::{Diagnostic, ServerCapabilities, Uri};
use serde_json::Value;

use crate::encoding::Encoding;
use crate::rpc::Connection;
use crate::semantic::Previous;
use crate::text::Text;

mod config;
mod event;
mod positions;
mod sync;

pub use config::{RestartPolicy, ServerConfig};
pub use event::{Event, Refresh, Reply, Status};
pub(crate) use positions::Mapper;
pub(crate) use sync::{SaveSync, held_text};

pub(crate) type Sink = Arc<dyn Fn(Event) + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Told {
    /// The server knows the document as the client does.
    Synced,
    /// The server has not been told the document is open.
    NeedsOpen,
    /// A change could not be sent; the next one sends the whole text.
    NeedsFullText,
}

pub(crate) struct Doc {
    pub(crate) language: String,
    pub(crate) version: i32,
    pub(crate) text: Text,
    pub(crate) sync: Told,
    pub(crate) tokens: Option<Previous>,
    pub(crate) pulled: Option<(String, Vec<Diagnostic>)>,
    /// Opened by `open_borrowed`, and not by an editor since.
    pub(crate) borrowed: bool,
}

pub(crate) struct State {
    pub(crate) status: Status,
    /// Counts processes, so that news from an earlier one is ignored.
    pub(crate) generation: u64,
    pub(crate) process: Option<ProcessId>,
    pub(crate) connection: Option<Arc<Connection>>,
    pub(crate) stderr: Arc<Mutex<Tail>>,
    pub(crate) capabilities: Option<Arc<ServerCapabilities>>,
    /// The capabilities as sent, to look up what lsp-types does not model.
    pub(crate) raw: Value,
    pub(crate) encoding: Encoding,
    pub(crate) documents: HashMap<Uri, Doc>,
    pub(crate) registrations: HashMap<String, (String, Value)>,
    pub(crate) settings: Value,
    pub(crate) crashes: u32,
    pub(crate) running_since: Option<Instant>,
}

pub(crate) struct Inner {
    pub(crate) config: ServerConfig,
    pub(crate) supervisor: Supervisor,
    pub(crate) sink: Sink,
    pub(crate) state: Mutex<State>,
    pub(crate) changed: Condvar,
}

impl Inner {
    pub(crate) fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock_repairing("language server state", State::repair)
    }

    pub(crate) fn emit(&self, event: Event) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.sink)(event)));
    }
}
