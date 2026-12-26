//! Installed packages with languages as the app hands them over (E549): their languages are read and their code is made
//! ready off the main thread, open editors follow, and the settings read here how each stands.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_core::settings::{SetError, Settings};
use ide_extension_host::{Decision, Error, Extensions};
use ide_extensions::{ExtensionId, Package, Support};
use ide_lsp::Language;
use serde::{Deserialize, Serialize};
use splat_i18n::t;

use crate::catalog::{Catalog, Entry, Wishes};
use crate::events::follower;
use crate::held::servers::State;
use crate::keys::{EXTENSION_LANGUAGES, EXTENSION_SERVER_CHOICE};
use crate::languages::custom_servers;
use crate::running::{end, renew_typescript};
use crate::state::{State as LspState, Way};
use crate::{consent, decorate, engine, host, lifecycle, packaged};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackagedLanguage {
    pub name: String,
    pub extension: ExtensionId,
    pub extension_name: String,
    pub standing: PackagedStanding,
    /// Whether the app serves its files too, and whether it goes before that.
    pub built_in: bool,
    pub first: bool,
    pub servers: Vec<String>,
    /// The one the user chose of them; none for the usual ones.
    pub chosen: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackagedStanding {
    /// The app or a server of the user's serves its files.
    BuiltIn,
    WithoutServer,
    /// Its server is looked for once a file is opened.
    NotStarted,
    /// It is looked for or loaded, in words.
    Working(String),
    Failed(String),
    Running,
}

/// A decision of the user on what an extension may do, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecidedRight {
    pub text: String,
    pub allowed: bool,
}

/// The packages this app has switched on, after each change of them. Those that are gone or came in another version
/// end before their place is taken.
pub fn use_installed_packages(state: &LspState, packages: &[Package]) {
    let known = &state.packaged;
    let gone = {
        let before = known.packages.borrow();
        let same = |one: &Package, other: &Package| one.root() == other.root();
        let missing = |from: &[Package], package: &Package| !from.iter().any(|one| same(one, package));
        let gone: Vec<ExtensionId> = before
            .iter()
            .filter(|package| missing(packages, package))
            .map(|package| package.manifest().id.clone())
            .collect();
        if gone.is_empty() && !packages.iter().any(|package| missing(&before, package)) {
            return;
        }
        gone
    };
    *known.packages.borrow_mut() = packages.to_vec();
    for id in &gone {
        known.troubles.borrow_mut().remove(id);
    }
    read_anew(state, gone, false);
}

/// Reads the languages of the packages from the disk, once the extensions in `gone` ended; `chosen` after another
/// choice of the user, which may move files between built-in servers and those of packages.
fn read_anew(state: &LspState, gone: Vec<ExtensionId>, chosen: bool) {
    let known = &state.packaged;
    let number = known.asked.get() + 1;
    known.asked.set(number);
    let (at_work, packages) = (known.engine.clone(), known.packages.borrow().clone());
    let (way, follower) = (state.way(), follower(state));
    let read = ide_ui_common::util::spawn("extension-languages", move || {
        if let Some(extensions) = engine::opened(&at_work) {
            for id in &gone {
                extensions.end(id);
            }
        }
        let catalog = Catalog::read(&packages, Wishes::of(&Settings::load_user()));
        way.soon(move |state| take(state, number, catalog, chosen));
        prepare(&way, &packages, || engine::open(&at_work, &follower));
    });
    if let Err(why) = read {
        ide_core::diag::report("reading the languages of extensions", why);
    }
}

/// The languages are those of `catalog` now: servers of packages that are gone end, and open editors go to the servers
/// of theirs.
fn take(state: &LspState, number: u64, catalog: Catalog, chosen: bool) {
    if state.packaged.asked.get() != number {
        return;
    }
    *state.packaged.catalog.borrow_mut() = Arc::new(catalog);
    let catalog = state.packaged.catalog.borrow().clone();
    let is_gone =
        |language: &Language| matches!(language, Language::Packaged(server) if catalog.package_of(server).is_none());
    let workspaces = state.lsp_workspaces.workspaces.borrow().clone();
    let mut ended = Vec::new();
    for workspace in &workspaces {
        for slot in workspace.slots.borrow().iter().filter(|slot| is_gone(&slot.language)) {
            end(state, slot);
            ended.push(slot.id);
        }
        workspace.slots.borrow_mut().retain(|slot| !is_gone(&slot.language));
    }
    let is_there = |(extension, _): &(String, String)| {
        let packages = state.packaged.packages.borrow();
        packages
            .iter()
            .any(|package| package.manifest().id.as_str() == extension)
    };
    for workspace in &workspaces {
        let mut extras = state.packaged.extras.borrow_mut();
        let Some(known) = extras.get_mut(&workspace.root) else {
            continue;
        };
        let before = known.len();
        known.retain(|key, _| is_there(key));
        let fewer = known.len() < before;
        if known.is_empty() {
            extras.remove(&workspace.root);
        }
        drop(extras);
        if fewer {
            renew_typescript(state, workspace, &follower(state));
        }
    }
    let custom = custom_servers();
    for view in host::all_editors() {
        for id in &ended {
            decorate::set_diagnostics_from(&*view, *id, &[]);
        }
        let built_in = |path: &Path| catalog.built_in(path, &custom).is_some();
        if view.document().path().is_some_and(|path| chosen || !built_in(path)) {
            lifecycle::opened_in(state, &*view);
        }
        view.packages_changed();
    }
    host::extensions_changed();
}

/// The packages whose code and grammars this version of the app compiled before.
#[derive(Default, Serialize, Deserialize)]
struct Prepared {
    app: String,
    folders: BTreeSet<PathBuf>,
}

/// Compiles the code and grammars of those of `packages` that this version of the app has not compiled yet, and tells
/// the main thread which cannot be used.
fn prepare(way: &Way, packages: &[Package], extensions: impl FnOnce() -> Result<Extensions, Error>) {
    let file = ide_core::paths::cache_dir().join("extensions").join("prepared.json");
    let app = &ide_core::identity().version;
    let before = ide_core::atomic_write::read_json::<Prepared>(&file).unwrap_or_else(|error| {
        ide_core::diag::report("reading which extensions are ready", error);
        None
    });
    let before = before.filter(|before| before.app == *app).unwrap_or_default();
    let mut now = Prepared {
        app: app.clone(),
        folders: BTreeSet::new(),
    };
    let mut wanting = Vec::new();
    for package in packages {
        if package.code_file().is_none() && package.manifest().grammars.is_empty() {
            continue;
        }
        if before.folders.contains(package.root()) {
            now.folders.insert(package.root().to_path_buf());
        } else {
            wanting.push(package);
        }
    }
    if wanting.is_empty() {
        return;
    }
    let extensions = extensions();
    for package in wanting {
        let id = package.manifest().id.clone();
        let trouble = match (package.support(), &extensions) {
            (Support::TooNew, _) => Some(t("Diese Erweiterung braucht eine neuere Version der App.").to_owned()),
            (Support::TooOld, _) => Some(t("Der Code der Erweiterung ist zu alt für diese App.").to_owned()),
            (Support::Works, Ok(extensions)) => match extensions.prepare(package) {
                Ok(_) => None,
                Err(Error::Stopped) => continue,
                Err(error) => Some(engine::words(&error)),
            },
            (Support::Works, Err(Error::Stopped)) => return,
            (Support::Works, Err(error)) => Some(engine::words(error)),
        };
        if trouble.is_none() {
            now.folders.insert(package.root().to_path_buf());
        }
        way.soon(move |state| {
            let changed = match trouble {
                Some(why) => state.packaged.troubles.borrow_mut().insert(id, why.clone()) != Some(why),
                None => state.packaged.troubles.borrow_mut().remove(&id).is_some(),
            };
            if changed {
                host::extensions_changed();
            }
        });
    }
    if let Err(error) = ide_core::atomic_write::write_json(&file, &now) {
        ide_core::diag::report("remembering the extensions that are ready", error);
    }
}

/// `extension` is about to be switched off, or removed for good if `forget`: all of it ends, and one that goes for good
/// loses its rights and the files it loaded.
pub fn end_extension(state: &LspState, extension: &ExtensionId, forget: bool) {
    let (engine, extension) = (state.packaged.engine.clone(), extension.clone());
    let (way, follower) = (state.way(), follower(state));
    ide_core::thread::detach_or_run("extensions", move || {
        if !forget {
            if let Some(extensions) = engine::opened(&engine) {
                extensions.end(&extension);
            }
            return;
        }
        let forgotten = engine::open(&engine, &follower).map(|extensions| {
            let forgotten = extensions.forget(&extension);
            engine::tell_rights(&way, &extensions, &extension);
            forgotten
        });
        match forgotten {
            Ok(Err(error)) => ide_core::diag::report("forgetting an extension", error),
            Err(error) => ide_core::diag::report("forgetting an extension", error),
            Ok(Ok(())) => {}
        }
    });
}

/// What the user decided `extension` may do, a line each; read from the disk at the first call, after which the host
/// hears of a change.
pub fn extension_rights(state: &LspState, extension: &ExtensionId) -> Vec<DecidedRight> {
    let known = state.packaged.rights.borrow().get(extension).cloned();
    let Some(known) = known else {
        let without_code = {
            let packages = state.packaged.packages.borrow();
            let package = packages.iter().find(|package| package.manifest().id == *extension);
            package.is_none_or(|package| package.code_file().is_none())
        };
        if !without_code {
            state.packaged.rights.borrow_mut().insert(extension.clone(), Vec::new());
            let (engine, extension) = (state.packaged.engine.clone(), extension.clone());
            let (way, follower) = (state.way(), follower(state));
            ide_core::thread::detach_or_run("extensions", move || match engine::open(&engine, &follower) {
                Ok(extensions) => engine::tell_rights(&way, &extensions, &extension),
                Err(error) => ide_core::diag::report("reading the rights of an extension", error),
            });
        }
        return Vec::new();
    };
    known
        .iter()
        .map(|(right, decision)| DecidedRight {
            text: consent::decided(right, *decision),
            allowed: *decision == Decision::Allowed,
        })
        .collect()
}

/// Takes back the user's decision on the right `extension_rights` puts as `line`: what runs of the extension ends, and
/// the next use asks again.
pub fn revoke_right(state: &LspState, extension: &ExtensionId, line: &str) {
    let right = {
        let rights = state.packaged.rights.borrow();
        let mut known = rights.get(extension).into_iter().flatten();
        known
            .find(|(right, decision)| consent::decided(right, *decision) == line)
            .map(|(right, _)| right.clone())
    };
    let Some(right) = right else { return };
    let (way, extension) = (state.way(), extension.clone());
    engine::tell(&state.packaged.engine, move |_, extensions| {
        if let Err(error) = extensions.revoke(&extension, Some(&right)) {
            ide_core::diag::report("taking back a right", error);
        }
        engine::tell_rights(&way, extensions, &extension);
    });
}

/// Why the code or a grammar of `extension` cannot be used here, if so.
pub fn extension_trouble(state: &LspState, extension: &ExtensionId) -> Option<String> {
    state.packaged.troubles.borrow().get(extension).cloned()
}

/// The languages of the packages that are switched on, by name.
pub fn packaged_languages(state: &LspState) -> Vec<PackagedLanguage> {
    let catalog = state.packaged.catalog.borrow().clone();
    let custom = custom_servers();
    let choices = Settings::load_user().get(&EXTENSION_SERVER_CHOICE);
    let mut languages: Vec<PackagedLanguage> = catalog
        .entries()
        .iter()
        .map(|entry| {
            let manifest = entry.package.manifest();
            let name = &entry.language.name;
            let (built_in, first) = (entry.is_built_in(&custom), catalog.goes_first(name));
            PackagedLanguage {
                name: name.clone(),
                extension: manifest.id.clone(),
                extension_name: manifest.name.clone(),
                standing: if built_in && !first {
                    PackagedStanding::BuiltIn
                } else {
                    standing(state, entry)
                },
                built_in,
                first,
                servers: entry.offered.clone(),
                chosen: choices.get(name).and_then(|servers| servers.first().cloned()),
            }
        })
        .collect();
    languages.sort_by_key(|language| language.name.to_lowercase());
    languages
}

/// What the user changes about a language of a package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguageUse<'a> {
    /// Whether it goes before the built-in one.
    First(bool),
    /// The only server that serves it, or the usual ones.
    Server(Option<&'a str>),
}

/// Keeps `wish` for the language `name` and has the open editors follow it.
pub fn use_language(state: &LspState, name: &str, wish: LanguageUse<'_>) -> Result<(), SetError> {
    let mut settings = Settings::load_user();
    match wish {
        LanguageUse::First(first) => {
            let mut names = settings.get(&EXTENSION_LANGUAGES);
            names.retain(|known| known != name);
            if first {
                names.push(name.to_owned());
            }
            settings.set(&EXTENSION_LANGUAGES, &names).map_err(SetError::Write)?;
        }
        LanguageUse::Server(server) => {
            let mut choices = settings.get(&EXTENSION_SERVER_CHOICE);
            match server {
                Some(server) => choices.insert(name.to_owned(), vec![server.to_owned()]),
                None => choices.remove(name),
            };
            settings
                .set(&EXTENSION_SERVER_CHOICE, &choices)
                .map_err(SetError::Write)?;
        }
    }
    read_anew(state, Vec::new(), true);
    Ok(())
}

fn standing(state: &LspState, entry: &Entry) -> PackagedStanding {
    if let Some(why) = extension_trouble(state, &entry.package.manifest().id) {
        return PackagedStanding::Failed(why);
    }
    let Some((Language::Packaged(main), _)) = entry.main() else {
        return PackagedStanding::WithoutServer;
    };
    let workspaces = state.lsp_workspaces.workspaces.borrow();
    let mut best = PackagedStanding::NotStarted;
    for workspace in workspaces.iter() {
        for slot in workspace.slots.borrow().iter() {
            if !matches!(&slot.language, Language::Packaged(server) if *server == main) {
                continue;
            }
            match &*slot.state.borrow() {
                State::Running(_) => return PackagedStanding::Running,
                State::Finding(_) => best = PackagedStanding::Working(packaged::looking(state, &main)),
                State::Failed(why) if best == PackagedStanding::NotStarted => {
                    best = PackagedStanding::Failed(why.clone());
                }
                _ => {}
            }
        }
    }
    best
}

/// The installed package with the language of the file `path` and that language, if it has a grammar and the app has no
/// colours of its own for the file; `first_line` is the document's, for a file whose name does not tell.
pub(crate) fn packaged_grammar(
    state: &LspState,
    path: &Path,
    first_line: Option<&str>,
) -> Option<(Package, ide_extensions::Language)> {
    let catalog = state.packaged.catalog.borrow();
    let entry = catalog.language_of(path, first_line)?;
    let grammar = entry.language.grammar.as_deref()?;
    entry.package.grammar_file(grammar)?;
    Some((entry.package.clone(), entry.language.clone()))
}

/// What ends the extensions as the app quits; from any thread.
pub fn ending_extensions(state: &LspState) -> impl FnOnce() + Send + 'static {
    let engine = state.packaged.engine.clone();
    move || engine::quit(&engine)
}
