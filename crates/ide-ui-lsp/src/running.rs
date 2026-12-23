//! Starting a server for a slot and ending it once nothing uses it.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_lsp::{Event, Language, NotFound, Server, ServerConfig};
use ide_process::Supervisor;
use ide_ui_common::util::{main_after, main_soon};
use splat_i18n::tf;

use crate::held::servers::{Follower, Slot, State, Workspace};
use crate::languages::{language_of, registry};
use crate::servers::{next_id, slot, version, views_of, workspace};
use crate::state::State as LspState;
use crate::{build_tags, host, lease};

/// The slot of `language` for the project root `root`, and whether it is new: started then, unless it was there.
pub(crate) fn slot_at(
    state: &LspState,
    workspace: &Rc<Workspace>,
    language: &Language,
    root: PathBuf,
    follower: Follower,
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
        #[cfg(feature = "selftest")]
        progress_at: std::cell::Cell::new(None),
        message: RefCell::new(None),
        hold: Cell::new(lease::Hold::default()),
        timer: Cell::new(false),
    });
    workspace.slots.borrow_mut().push(slot.clone());
    find(&workspace.root, &slot, follower);
    (slot, true)
}

/// Looks for the slot's server off the main thread and starts it when found; in a remote workspace's copy only one of
/// the app's tools folder, whose program alone the supervisor then lets through the copy's fence (E213, E215).
pub(crate) fn find(folder: &Path, slot: &Slot, follower: Follower) {
    let (folder, id, language, root) = (folder.to_path_buf(), slot.id, slot.language.clone(), slot.root.clone());
    let copy = host::copy_of(&folder);
    let cancel = ide_lsp::Cancel::new();
    *slot.state.borrow_mut() = State::Finding(cancel.clone());
    if let Err(why) = ide_ui_common::util::spawn("lsp-find", move || {
        let registry = registry();
        let found = match &copy {
            Some(copy) => registry.in_copy(&language, &root, copy).inspect(|config| {
                Supervisor::global().let_server_through(&copy.folder, config.program());
            }),
            None => registry.find(&language, &root, &folder).map(|launch| {
                let env =
                    ide_ui_common::workspace_host::environment_in(&folder, std::time::Duration::ZERO, Some(&cancel));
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
        main_soon(move || follower.found(&folder, id, found));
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
    found: Result<ServerConfig, NotFound>,
    follower: Follower,
) -> bool {
    let Some(slot) = slot(lsp, folder, id) else {
        return false;
    };
    let state = match found {
        Err(missing) => State::Missing(missing),
        Ok(mut config) => {
            config.client_watches_files = true;
            let label = config.label.clone();
            let root = folder.to_path_buf();
            let sink = move |event: Event| {
                let root = root.clone();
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
        lsp.lsp_diagnostics.started(&slot.root, slot.language.clone());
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
            let Some(language_id) =
                companion.or_else(|| view.document().path().and_then(language_of).map(|(_, id)| id))
            else {
                continue;
            };
            let text = view.document().text().clone();
            server.open(&uri, &language_id, version(&*view), text);
        }
    }
    true
}

/// Stops the slot's server, whose diagnostics then leave `state`, or ends its installation.
pub(crate) fn end(state: &LspState, slot: &Slot) {
    match &*slot.state.borrow() {
        State::Running(server) => {
            server.stop();
            state.lsp_diagnostics.stopped(&slot.root, &slot.language);
        }
        State::Installing(cancel, _) | State::Finding(cancel) => cancel.cancel(),
        _ => {}
    }
}

/// Looks, once the lease and the grace after the last editor run out, whether the slot should end.
pub(crate) fn end_later(folder: &Path, slot: &Slot) {
    if slot.timer.replace(true) {
        return;
    }
    let now = std::time::Instant::now();
    let wait = slot.hold.get().next_check(now).saturating_duration_since(now);
    let (folder, id) = (folder.to_path_buf(), slot.id);
    main_after(wait, move || end_if_unused(&folder, id));
}

/// Ends slot `id` of the window of `folder` unless an editor or a lease holds it, or it installs.
pub(crate) fn end_if_unused(folder: &Path, id: u64) {
    let state = host::state();
    let (Some(workspace), Some(slot)) = (workspace(&state, folder), slot(&state, folder, id)) else {
        return;
    };
    slot.timer.set(false);
    let installing = matches!(&*slot.state.borrow(), State::Installing(..));
    let editors = views_of(folder, id).len();
    if installing || editors > 0 {
        return;
    }
    if !slot.hold.get().due(std::time::Instant::now(), editors) {
        end_later(folder, &slot);
        return;
    }
    end(&state, &slot);
    workspace.slots.borrow_mut().retain(|s| s.id != id);
}
