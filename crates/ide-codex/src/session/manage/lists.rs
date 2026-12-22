//! The calls of a session that read lists: hooks, permission profiles, apps, experimental features, memories,
//! collaboration modes and token usage. Paginated lists are read to their end on a thread of their own.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use ide_agent_core::json::read;
use serde_json::{Value, json};

use crate::CodexError;
use crate::manage::{App, CollaborationMode, ExperimentalFeature, Hooks, MemoryStatus, PermissionProfile, Usage};
use crate::protocol::{Cursor, Data, EnablementSet, Page, method};
use crate::session::{REQUEST_TIMEOUT, Reply, Session, SessionError, Shared, reply};

/// How long one page of apps may take: Codex fetches the connectors remotely, which took over 30 s in measurements.
const APPS_TIMEOUT: Duration = Duration::from_secs(300);

/// The most pages one list reads.
const MAX_PAGES: usize = 50;

/// The list under `data` as the type `T`.
fn data<T: serde::de::DeserializeOwned>(result: Value) -> Result<T, SessionError> {
    reply::typed(read::<Data>(&result).data)
}

/// Reads every page of `method`, each within `timeout`, following `nextCursor`.
fn collect(shared: &Arc<Shared>, method: &str, params: &Value, timeout: Duration) -> Result<Value, SessionError> {
    let mut all = Vec::new();
    let mut seen = HashSet::new();
    let mut cursor: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut page_params = params.clone();
        if let Some(cursor) = &cursor {
            page_params["cursor"] = json!(cursor);
        }
        let page = shared
            .call(method, page_params, None, reply::raw)
            .patient(timeout)
            .wait()?;
        let page: Page = read(&page);
        let items = page
            .data
            .ok_or_else(|| SessionError::Own(CodexError::Malformed(format!("{method} has no data"))))?;
        all.extend(items);
        match page.next_cursor.as_ref().and_then(Cursor::next) {
            Some(next) if seen.insert(next.to_string()) => cursor = Some(next.to_string()),
            _ => break,
        }
    }
    Ok(json!({"data": all}))
}

impl Shared {
    /// Every page of `method` with `params` as one list, read as `read` says.
    fn all_pages<T: Send + 'static>(
        self: &Arc<Self>,
        method: &'static str,
        params: Value,
        timeout: Duration,
        read: reply::Read<T>,
    ) -> Reply<T> {
        let (tx, reply) = self.detached(timeout * 4, read);
        let shared = self.clone();
        let spawned = std::thread::Builder::new()
            .name("codex-pages".into())
            .spawn(move || drop(tx.send(collect(&shared, method, &params, timeout))));
        if let Err(error) = spawned {
            let (tx, failed) = self.detached(timeout, read);
            drop(tx.send(Err(SessionError::NotStarted(ide_agent_core::Cause::new(error)))));
            return failed;
        }
        reply
    }
}

impl Session {
    /// The hooks of this thread, or of the project folder before it opened.
    pub fn hooks(&self) -> Reply<Vec<Hooks>> {
        let params = match self.session_id() {
            Some(thread) => json!({"threadId": thread}),
            None => json!({"cwds": [self.shared.launch.folder().to_string_lossy()]}),
        };
        self.shared.call(method::HOOKS_LIST, params, None, data)
    }

    /// The permission profiles Codex offers for the project folder.
    pub fn permission_profiles(&self) -> Reply<Vec<PermissionProfile>> {
        let params = json!({"cwd": self.shared.launch.folder().to_string_lossy()});
        self.shared
            .all_pages(method::PERMISSION_PROFILE_LIST, params, REQUEST_TIMEOUT, data)
    }

    /// The apps (connectors); reading them can take minutes.
    pub fn apps(&self) -> Reply<Vec<App>> {
        let mut params = json!({});
        if let Some(thread) = self.session_id() {
            params["threadId"] = json!(thread);
        }
        self.shared.all_pages(method::APP_LIST, params, APPS_TIMEOUT, data)
    }

    /// The experimental features and whether each is on.
    pub fn experimental_features(&self) -> Reply<Vec<ExperimentalFeature>> {
        let mut params = json!({});
        if let Some(thread) = self.session_id() {
            params["threadId"] = json!(thread);
        }
        self.shared
            .all_pages(method::EXPERIMENTAL_FEATURE_LIST, params, REQUEST_TIMEOUT, data)
    }

    /// Turns the experimental feature `name` on or off for the running server, every thread of it, until it ends;
    /// the answer is what is set now, by name.
    pub fn set_experimental_feature(&self, name: &str, enabled: bool) -> Reply<BTreeMap<String, bool>> {
        fn enablement(result: Value) -> Result<BTreeMap<String, bool>, SessionError> {
            reply::typed(read::<EnablementSet>(&result).enablement)
        }
        let params = json!({"enablement": {name: enabled}});
        self.shared
            .call(method::EXPERIMENTAL_FEATURE_ENABLEMENT_SET, params, None, enablement)
    }

    /// Where the memories stand (experimental).
    pub fn memory_status(&self) -> Reply<MemoryStatus> {
        self.shared.call(method::MEMORY_STATUS, json!({}), None, reply::typed)
    }

    /// Forgets the memories (experimental).
    pub fn memory_reset(&self) -> Reply<()> {
        self.shared.call(method::MEMORY_RESET, Value::Null, None, reply::unit)
    }

    /// The collaboration modes, such as plan (experimental).
    pub fn collaboration_modes(&self) -> Reply<Vec<CollaborationMode>> {
        self.shared.call(method::COLLABORATION_MODE_LIST, json!({}), None, data)
    }

    pub fn usage(&self) -> Reply<Usage> {
        self.shared
            .call(method::ACCOUNT_USAGE_READ, json!({}), None, reply::typed)
    }
}
