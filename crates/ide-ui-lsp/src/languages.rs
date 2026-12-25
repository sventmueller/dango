//! The languages of files, those the user set up a server for first and those of installed packages last, and where
//! their servers are.

use std::cell::RefCell;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use ide_core::settings::{Key, Settings};
use ide_lsp::{CustomServer, Language, Registry};
use ide_process::Supervisor;

use crate::catalog::Entry;
use crate::editor::Editor;
use crate::state::State as LspState;

/// The language servers the user set up, which take their files from the built-in ones.
pub const LANGUAGE_SERVERS: Key<Vec<CustomServer>> =
    Key::user("languageServers", ide_core::settings::Sharing::PerMac, Vec::new);

/// The most characters of a first line that are compared with the patterns of packages.
const LONGEST_LINE: usize = 1000;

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

/// The language of `path` and the document's language id: the user's servers first, then the built-in languages, then
/// those of installed packages (E549).
pub(crate) fn language_of(state: &LspState, path: &Path) -> Option<(Language, String)> {
    by_name(state, path, None)
}

/// The language of the document of `view`, as `language_of`, which its first line may tell where its name does not.
pub(crate) fn language_in(state: &LspState, view: &dyn Editor) -> Option<(Language, String)> {
    let document = view.document();
    by_name(state, document.path()?, first_line(view).as_deref())
}

fn by_name(state: &LspState, path: &Path, first_line: Option<&str>) -> Option<(Language, String)> {
    let catalog = state.packaged.catalog.borrow();
    catalog
        .built_in(path, &custom_servers())
        .or_else(|| catalog.language_of(path, first_line)?.main())
}

/// The servers beside the main one that a file of a package's language is opened on, in the window of `folder`, each
/// with its id for the language: the package's others, and TypeScript's where a package taught it `language_id`, as
/// Vue's does.
pub(crate) fn beside(
    state: &LspState,
    folder: &Path,
    path: &Path,
    first_line: Option<&str>,
    language_id: &str,
) -> Vec<(Language, String)> {
    let catalog = state.packaged.catalog.borrow();
    if catalog.built_in(path, &custom_servers()).is_some() {
        return Vec::new();
    }
    let entry = catalog.language_of(path, first_line);
    let mut beside = entry.map_or_else(Vec::new, Entry::beside);
    let extras = state.packaged.extras.borrow();
    if let Some(taught) = extras.get(folder) {
        // Vue's plugin names its language `vue.js`, as the editor the extension is for calls it, not by the protocol's id.
        let names = [entry.map(Entry::lower_name), Some(language_id.to_owned())];
        let known = |name: &String| taught.values().any(|extra| extra.teaches(name));
        beside.extend(
            names
                .into_iter()
                .flatten()
                .find(known)
                .map(|name| (Language::TypeScript, name)),
        );
    }
    beside
}

/// The first line of the document of `view`, unless the editor knows its language without it.
pub(crate) fn first_line(view: &dyn Editor) -> Option<String> {
    let document = view.document();
    if document.language().is_some() {
        return None;
    }
    let line = document.text().line_head(0, LONGEST_LINE)?;
    Some(line.trim_end_matches(['\n', '\r']).to_owned())
}

/// The registry, built once the login shell's environment is known; blocks until then, so only off the main thread.
pub(crate) fn registry() -> Arc<Registry> {
    REGISTRY
        .get_or_init(|| {
            let environment = ide_ui_common::workspace_host::environment(Duration::from_secs(20));
            let registry = Registry::new(Supervisor::global(), environment);
            ide_lsp::sweep_tools(registry.tools());
            Arc::new(registry)
        })
        .clone()
}

/// Reads the user's language servers anew when next asked for.
pub(crate) fn forget_custom_servers() {
    CUSTOM.with(|cell| cell.borrow_mut().take());
}
