//! Starting a server for a slot and ending it once nothing uses it.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use ide_core::settings::Settings;
use ide_lsp::{Event, Language, PackagedServer, Server, ServerConfig, Status, uri};
use ide_process::Supervisor;
use ide_ui_common::util::{main_after, main_soon};
use splat_i18n::{t, tf};

use crate::chosen::choices;
use crate::editor::Editor;
use crate::engine::TYPESCRIPT;
use crate::held::packaged::Extra;
use crate::held::servers::{Absent, Follower, Hold, Settling, Slot, State, Workspace};
use crate::keys::PHP_SERVER;
use crate::languages::{beside, first_line, language_in, registry};
use crate::servers::{next_id, slot, version, views_of, workspace};
use crate::state::State as LspState;
use crate::{build_tags, host, license, packaged};

/// How long the end of a server is waited for before the server on this Mac may start its own.
const ENDING: Duration = Duration::from_secs(5);

/// The slot of `language` for the project root `root`, and whether it is new: started then, unless it was there.
pub(crate) fn slot_at(
    state: &LspState,
    workspace: &Rc<Workspace>,
    language: &Language,
    root: PathBuf,
    follower: &Follower,
) -> (Rc<Slot>, bool) {
    if let Some(found) = workspace
        .slots
        .borrow()
        .iter()
        .find(|s| s.language == *language && s.root == root)
    {
        return (found.clone(), false);
    }
    let slot = Rc::new(Slot {
        id: next_id(state),
        language: language.clone(),
        root,
        state: RefCell::new(State::Finding(ide_lsp::Cancel::new())),
        progress: RefCell::new(BTreeMap::new()),
        settling: Cell::default(),
        #[cfg(feature = "selftest")]
        progress_at: std::cell::Cell::new(None),
        message: RefCell::new(None),
        hold: Cell::new(Hold::default()),
        timer: Cell::new(false),
    });
    workspace.slots.borrow_mut().push(slot.clone());
    find(state, &workspace.root, &slot, follower);
    (slot, true)
}

/// Whether the server of `language` checks as the user chose: on a remote workspace's `copy` only the shell's, since the
/// others have no checks there that the choice could name.
pub(crate) fn follows_checker(copy: bool, language: &Language) -> bool {
    !copy || *language == Language::Shell
}

/// Looks for the slot's server off the main thread and starts it when found; in a remote workspace's copy only one of
/// the app's tools folder, whose program alone the supervisor then lets through the copy's fence.
pub(crate) fn find(state: &LspState, folder: &Path, slot: &Slot, follower: &Follower) {
    slot.settling.set(Settling::Busy);
    if let Language::Packaged(server) = &slot.language {
        return packaged::find(state, folder, slot, server, follower);
    }
    let (folder, id, language, root) = (folder.to_path_buf(), slot.id, slot.language.clone(), slot.root.clone());
    let copy = host::copy_of(&folder);
    let (php, secrets) = match language {
        Language::Php => {
            let choice = Settings::load_user().get(&PHP_SERVER);
            *state.php_server.borrow_mut() = Some(choice.clone());
            (choice, host::secrets())
        }
        _ => Default::default(),
    };
    let plugins = language == Language::TypeScript && state.packaged.extras.borrow().contains_key(&folder);
    // The server on this Mac runs none for a copy, whose project lies on another machine.
    let alone = copy.is_none().then(|| host::tell_server(&folder, true));
    let cancel = ide_lsp::Cancel::new();
    let follower = follower.clone();
    *slot.state.borrow_mut() = State::Finding(cancel.clone());
    if let Err(why) = ide_ui_common::util::spawn("lsp-find", move || {
        if let Some(alone) = alone {
            alone();
        }
        let registry = registry();
        let found = match &copy {
            Some(copy) => registry.in_copy(&language, &root, copy).inspect(|config| {
                Supervisor::global().let_server_through(&copy.folder, config.program());
            }),
            None => match language {
                Language::Php => registry.php(&php, &root),
                // TypeScript's own server takes no plugins.
                Language::TypeScript if plugins => registry.vtsls(&root),
                _ => registry.find(&language, &root, &folder),
            }
            .map(|launch| {
                let env = ide_ui_common::workspace_host::environment_in(&folder, Duration::ZERO, Some(&cancel));
                let mut config = if env.is_empty() {
                    registry.config(&launch, &root)
                } else {
                    registry.config_in(&launch, &root, env)
                };
                if language == Language::Go {
                    config.set_go_build_tags(&build_tags::of(&folder));
                }
                config
            }),
        };
        let found = found.map(|mut config| {
            if let Some(key) = secrets.and_then(license::for_start) {
                config.set_intelephense_key(&key);
            }
            config
        });
        main_soon(move || {
            // The slot ended or searches anew, which this answer must not start a second server for.
            if cancel.is_cancelled() {
                return;
            }
            let found = found.map(|mut config| {
                if follows_checker(copy.is_some(), &language) {
                    config.set_checker(&language, &choices(&folder));
                }
                config
            });
            follower.found(&folder, id, found.map_err(Absent::Missing));
        });
    }) {
        *slot.state.borrow_mut() = State::Failed(why.0);
    }
}

/// The search for the server of slot `id` of the window of `folder` ended: the slot starts what was `found`, or keeps
/// what is missing, and its editors open on a running server, whose events `follower` hears; whether the slot is still
/// there.
pub(crate) fn found_server(
    lsp: &LspState,
    folder: &Path,
    id: u64,
    found: Result<ServerConfig, Absent>,
    follower: &Follower,
) -> bool {
    let Some(slot) = slot(lsp, folder, id) else {
        return false;
    };
    let state = match found {
        Err(Absent::Missing(missing)) => State::Missing(missing),
        Err(Absent::Failed(why)) => State::Failed(why),
        Ok(mut config) => {
            if slot.language == Language::TypeScript && config.label == TYPESCRIPT {
                let extras = lsp.packaged.extras.borrow();
                for extra in extras.get(folder).into_iter().flat_map(BTreeMap::values) {
                    config.add(extra.options.clone(), extra.settings.clone());
                }
            }
            config.client_watches_files = true;
            let label = config.label.clone();
            let (root, follower) = (folder.to_path_buf(), follower.clone());
            let sink = move |event: Event| {
                let (root, follower) = (root.clone(), follower.clone());
                main_soon(move || follower.reported(root, id, event));
            };
            match Server::start(Supervisor::global(), config, sink) {
                Ok(server) => State::Running(server),
                Err(error) => State::Failed(tf("{} startet nicht: {}", &[&label, &error.to_string()])),
            }
        }
    };
    *slot.state.borrow_mut() = state;
    if let State::Running(server) = &*slot.state.borrow() {
        lsp.lsp_diagnostics.started(slot.id, &slot.root);
        for view in views_of(folder, id) {
            let Some(uri) = view.lsp().borrow().uri.clone() else {
                continue;
            };
            let companion = view
                .lsp()
                .borrow()
                .companions
                .iter()
                .find(|(slot, _)| *slot == id)
                .map(|(_, language_id)| language_id.clone());
            let Some(language_id) = companion.or_else(|| language_in(lsp, &*view).map(|(_, id)| id)) else {
                continue;
            };
            let text = view.document().text().clone();
            server.open(&uri, &language_id, version(&*view), text);
        }
    }
    true
}

/// Stops the slot's server, whose diagnostics then leave `state`; an installation goes on for the other windows.
pub(crate) fn end(state: &LspState, slot: &Slot) {
    match &*slot.state.borrow() {
        State::Running(server) => {
            server.stop();
            state.lsp_diagnostics.stopped(slot.id);
        }
        State::Finding(cancel) => {
            cancel.cancel();
            packaged::give_up(state, slot);
        }
        _ => {}
    }
}

/// Tells the server on this Mac that no server of the app serves the window of `folder` any more, once those `ended`
/// are gone, so that its own may start.
pub(crate) fn let_go(folder: &Path, ended: Vec<Server>) {
    if host::copy_of(folder).is_some() {
        return;
    }
    let over = host::tell_server(folder, false);
    let told = ide_ui_common::util::spawn("lsp-end", move || {
        for server in ended {
            if !server.wait_for(ENDING, |status| status == Status::Stopped) {
                ide_ui_common::diag::report("ending a language server", server.label());
            }
        }
        over();
    });
    if let Err(why) = told {
        ide_ui_common::diag::report("telling the server that the language servers ended", why.0);
    }
}

/// Looks, once the lease and the grace after the last editor run out, whether the slot should end.
pub(crate) fn end_later(state: &LspState, folder: &Path, slot: &Slot) {
    if slot.timer.replace(true) {
        return;
    }
    let now = std::time::Instant::now();
    let wait = slot.hold.get().next_check(now).saturating_duration_since(now);
    let (way, folder, id) = (state.way(), folder.to_path_buf(), slot.id);
    main_after(wait, move || {
        way.with(|state| end_if_unused(state, &folder, id));
    });
}

/// Ends slot `id` of the window of `folder` unless an editor or a lease holds it.
pub(crate) fn end_if_unused(state: &LspState, folder: &Path, id: u64) {
    let (Some(workspace), Some(slot)) = (workspace(state, folder), slot(state, folder, id)) else {
        return;
    };
    slot.timer.set(false);
    let editors = views_of(folder, id).len();
    if editors > 0 {
        return;
    }
    if !slot.hold.get().due(std::time::Instant::now(), editors) {
        end_later(state, folder, &slot);
        return;
    }
    end(state, &slot);
    workspace.slots.borrow_mut().retain(|s| s.id != id);
}

/// Opens `view`, whose file is `path`, on the server of a `language` beside its main one, started if new, under the
/// language's id there.
pub(crate) fn open_beside(
    state: &LspState,
    view: &dyn Editor,
    workspace: &Rc<Workspace>,
    path: &Path,
    language: (&Language, &str),
    follower: &Follower,
) {
    let (language, language_id) = language;
    let root = ide_lsp::root(language, path, &workspace.root);
    let (slot, _) = slot_at(state, workspace, language, root, follower);
    view.lsp()
        .borrow_mut()
        .companions
        .push((slot.id, language_id.to_string()));
    if let State::Running(server) = &*slot.state.borrow() {
        let text = view.document().text().clone();
        server.open(&uri::from_path(path), language_id, version(view), text);
    }
}

/// `server`, a package's, wants the TypeScript servers of the window of `folder` to be told `extra` from now on: they
/// start anew with it, and the open files of the languages it teaches them open there too. The slots that changed.
pub(crate) fn taught(
    state: &LspState,
    folder: &Path,
    server: &PackagedServer,
    extra: Option<Extra>,
    follower: &Follower,
) -> Vec<u64> {
    let Some(workspace) = workspace(state, folder) else {
        return Vec::new();
    };
    let key = (server.extension.clone(), server.server.clone());
    {
        let mut extras = state.packaged.extras.borrow_mut();
        let known = extras.entry(folder.to_path_buf()).or_default();
        let before = match extra.clone() {
            Some(extra) => known.insert(key, extra),
            None => known.remove(&key),
        };
        if known.is_empty() {
            extras.remove(folder);
        }
        if before == extra {
            return Vec::new();
        }
    }
    let changed = renew_typescript(state, &workspace, follower);
    if extra.is_some() {
        for view in host::all_editors() {
            if view.project_root().as_deref() == Some(folder) {
                open_taught(state, &*view, &workspace, follower);
            }
        }
    }
    changed
}

/// The TypeScript servers of `workspace` start anew, with what packages want them to be told now; their slots.
pub(crate) fn renew_typescript(state: &LspState, workspace: &Workspace, follower: &Follower) -> Vec<u64> {
    let slots: Vec<Rc<Slot>> = workspace.slots.borrow().clone();
    let typescript = slots.iter().filter(|slot| slot.language == Language::TypeScript);
    typescript
        .map(|slot| {
            end(state, slot);
            find(state, &workspace.root, slot, follower);
            slot.id
        })
        .collect()
}

/// Opens `view` on TypeScript's server if a package taught it the language there and it is not open on it.
fn open_taught(state: &LspState, view: &dyn Editor, workspace: &Rc<Workspace>, follower: &Follower) {
    let Some((Language::Packaged(_), language_id)) = language_in(state, view) else {
        return;
    };
    let ids: Vec<u64> = {
        let view_state = view.lsp().borrow();
        if view_state.slot.is_none() {
            return;
        }
        view_state.companions.iter().map(|(id, _)| *id).collect()
    };
    let is_open = ids
        .into_iter()
        .filter_map(|id| slot(state, &workspace.root, id))
        .any(|slot| slot.language == Language::TypeScript);
    let path = view.document().path().map(Path::to_path_buf);
    if let Some(path) = path.filter(|path| path.starts_with(&workspace.root))
        && !is_open
    {
        let first_line = first_line(view);
        let servers = beside(state, &workspace.root, &path, first_line.as_deref(), &language_id);
        for (language, id) in servers.iter().filter(|(language, _)| *language == Language::TypeScript) {
            open_beside(state, view, workspace, &path, (language, id), follower);
        }
    }
}

/// The servers of `extension` end, and their slots say so until something looks for them anew; the slots with their
/// windows' folders.
pub(crate) fn stop_extension(state: &LspState, extension: &str) -> Vec<(PathBuf, u64)> {
    let workspaces = state.lsp_workspaces.workspaces.borrow().clone();
    let mut stopped = Vec::new();
    for workspace in workspaces {
        for slot in workspace.slots.borrow().iter() {
            if !packaged::is_from(&slot.language, extension) {
                continue;
            }
            match &*slot.state.borrow() {
                State::Running(server) => {
                    server.stop();
                    state.lsp_diagnostics.stopped(slot.id);
                }
                State::Finding(cancel) => cancel.cancel(),
                _ => continue,
            }
            *slot.state.borrow_mut() = State::Failed(t("Die Erweiterung wurde beendet").to_owned());
            stopped.push((workspace.root.clone(), slot.id));
        }
    }
    stopped
}
