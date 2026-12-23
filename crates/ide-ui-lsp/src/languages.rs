//! The languages of files, those the user set up a server for first, and where their servers are.

use std::cell::RefCell;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use ide_core::settings::{Key, Settings};
use ide_lsp::{CustomServer, Language, Registry};
use ide_process::Supervisor;

/// The language servers the user set up, which take their files from the built-in ones.
pub const LANGUAGE_SERVERS: Key<Vec<CustomServer>> =
    Key::user("languageServers", ide_core::settings::Sharing::PerMac, Vec::new);

thread_local! {
    static CUSTOM: RefCell<Option<Vec<Arc<CustomServer>>>> = const { RefCell::new(None) };
}

static REGISTRY: OnceLock<Arc<Registry>> = OnceLock::new();

/// The language servers the user set up, read from the settings once and again after `servers_changed`.
pub(crate) fn custom_servers() -> Vec<Arc<CustomServer>> {
    CUSTOM.with(|cell| {
        cell.borrow_mut()
            .get_or_insert_with(|| {
                Settings::load_user()
                    .get(&LANGUAGE_SERVERS)
                    .into_iter()
                    .map(Arc::new)
                    .collect()
            })
            .clone()
    })
}

/// The language of `path` and the document's language id, the user's servers first.
pub(crate) fn language_of(path: &Path) -> Option<(Language, String)> {
    Language::detect(path, &custom_servers())
}

/// The registry, built once the login shell's environment is known; blocks until then, so only off the main thread.
pub(crate) fn registry() -> Arc<Registry> {
    REGISTRY
        .get_or_init(|| {
            let environment = ide_ui_common::workspace_host::environment(Duration::from_secs(20));
            Arc::new(Registry::new(Supervisor::global(), environment))
        })
        .clone()
}

/// Reads the user's language servers anew when next asked for.
pub(crate) fn forget_custom_servers() {
    CUSTOM.with(|cell| cell.borrow_mut().take());
}
