//! Finding the servers of a window and of an editor.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_lsp::lsp_types::Uri;
use ide_lsp::{Language, Server};

use crate::editor::Editor;
use crate::held::servers::{Slot, State, Workspace};
use crate::host;
use crate::state::State as LspState;

/// The protocol's error for an answer the server dropped because the document changed meanwhile; asking again helps.
pub(crate) const CONTENT_MODIFIED: i64 = -32801;

/// An id that no slot, editor or request of `state` had before.
pub(crate) fn next_id(state: &LspState) -> u64 {
    let next = &state.lsp_workspaces.next_id;
    let id = next.get();
    next.set(id + 1);
    id
}

pub(crate) fn workspace(state: &LspState, root: &Path) -> Option<Rc<Workspace>> {
    state
        .lsp_workspaces
        .workspaces
        .borrow()
        .iter()
        .find(|w| w.root == root)
        .cloned()
}

/// The servers of the window folder `root` in `state`, made empty when it has none yet.
pub(crate) fn workspace_or_new(state: &LspState, root: &Path) -> Rc<Workspace> {
    let mut all = state.lsp_workspaces.workspaces.borrow_mut();
    if let Some(existing) = all.iter().find(|w| w.root == root) {
        return existing.clone();
    }
    let created = Rc::new(Workspace {
        root: root.to_path_buf(),
        slots: RefCell::new(vec![]),
    });
    all.push(created.clone());
    created
}

pub(crate) fn slot(state: &LspState, root: &Path, id: u64) -> Option<Rc<Slot>> {
    workspace(state, root)?
        .slots
        .borrow()
        .iter()
        .find(|s| s.id == id)
        .cloned()
}

/// The window folder of `view`, if servers may start for it: the user trusts it, or it is a remote workspace's copy,
/// whose servers run restricted.
pub(crate) fn serving_root(view: &dyn Editor) -> Option<PathBuf> {
    let root = view.project_root()?;
    serves(&root).then_some(root)
}

/// Whether servers may start for the window folder `folder`, as `serving_root` says.
pub(crate) fn serves(folder: &Path) -> bool {
    host::is_trusted(folder) || host::copy_of(folder).is_some()
}

/// The running main server of `view`; for a package's language the first that runs of its servers, which complete each
/// other.
pub(crate) fn server_of(state: &LspState, view: &dyn Editor) -> Option<(Server, Uri)> {
    main_servers(state, view).into_iter().next()
}

/// The servers that answer for `view` as its main one, in the order they are asked: one, or for a package's language all
/// it brings that run.
pub(crate) fn main_servers(state: &LspState, view: &dyn Editor) -> Vec<(Server, Uri)> {
    let Some(root) = view.project_root() else {
        return Vec::new();
    };
    let main = view.lsp().borrow().slot;
    let packaged = main
        .and_then(|id| slot(state, &root, id))
        .is_some_and(|slot| matches!(slot.language, Language::Packaged(_)));
    let answers = |id: u64| {
        main == Some(id) || (packaged && slot(state, &root, id).is_some_and(|slot| !slot.language.is_companion()))
    };
    servers_of(state, view)
        .into_iter()
        .filter(|(id, _, _)| answers(*id))
        .map(|(_, server, uri)| (server, uri))
        .collect()
}

/// The main servers of `view` to ask one after the other until one has an answer: those that offer `capability` or
/// registered `method`, else the first alone, which then says that it does not.
pub(crate) fn servers_in_turn(
    state: &LspState,
    view: &dyn Editor,
    capability: &str,
    method: &str,
) -> VecDeque<(Server, Uri)> {
    let servers = main_servers(state, view);
    let (mut offering, others): (VecDeque<_>, VecDeque<_>) = servers
        .into_iter()
        .partition(|(server, _)| server.offers(capability, method));
    if offering.is_empty() {
        offering.extend(others.into_iter().next());
    }
    offering
}

/// The first of the main servers of `view` that offers `capability` or registered `method`, else the first.
pub(crate) fn server_offering(
    state: &LspState,
    view: &dyn Editor,
    capability: &str,
    method: &str,
) -> Option<(Server, Uri)> {
    servers_in_turn(state, view, capability, method).pop_front()
}

/// The running servers of `view`, the main one first, each with its slot's id.
pub(crate) fn servers_of(state: &LspState, view: &dyn Editor) -> Vec<(u64, Server, Uri)> {
    let Some(root) = view.project_root() else {
        return Vec::new();
    };
    let (ids, uri) = {
        let view_state = view.lsp().borrow();
        let ids: Vec<u64> = view_state
            .slot
            .into_iter()
            .chain(view_state.companions.iter().map(|(id, _)| *id))
            .collect();
        (ids, view_state.uri.clone())
    };
    let Some(uri) = uri else { return Vec::new() };
    ids.into_iter()
        .filter_map(|id| {
            let slot = slot(state, &root, id)?;
            let running = slot.state.borrow();
            match &*running {
                State::Running(server) => Some((id, server.clone(), uri.clone())),
                _ => None,
            }
        })
        .collect()
}

/// Reports why `what` failed to go to a server, unless the server just does not run.
pub(crate) fn was_sent<T>(what: &str, sent: Result<T, ide_lsp::Error>) {
    match sent {
        Ok(_) | Err(ide_lsp::Error::NotRunning | ide_lsp::Error::ServerGone) => {}
        Err(error) => ide_core::diag::report(what, error),
    }
}

/// The running server of slot `id` for `view`, main or second.
pub(crate) fn server_by_id(state: &LspState, view: &dyn Editor, id: u64) -> Option<(Server, Uri)> {
    servers_of(state, view)
        .into_iter()
        .find(|(slot, _, _)| *slot == id)
        .map(|(_, server, uri)| (server, uri))
}

pub(crate) fn version(view: &dyn Editor) -> i32 {
    i32::try_from(view.document().revision().get()).unwrap_or(i32::MAX)
}

/// The open editors of the window of `folder` that belong to slot `id`.
pub(crate) fn views_of(folder: &Path, id: u64) -> Vec<Box<dyn Editor>> {
    host::all_editors()
        .into_iter()
        .filter(|v| {
            let state = v.lsp().borrow();
            state.slot == Some(id) || state.companions.iter().any(|(slot, _)| *slot == id)
        })
        .filter(|v| v.project_root().as_deref() == Some(folder))
        .collect()
}
