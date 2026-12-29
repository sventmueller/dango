//! Opening documents on their servers, telling them of changes and letting go of them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_document::Change;
use ide_lsp::lsp_types::TextDocumentContentChangeEvent;
use ide_lsp::{Language, offsets as text, uri};
use objc2::sel;

use crate::LspState;
use crate::chosen::choices;
use crate::editor::{Editor, state_of};
use crate::events::follower;
use crate::held::servers::{Slot, State, Workspace};
use crate::host;
use crate::languages::{beside, first_line, language_in};
use crate::refreshing::{REFRESH_DELAY, withdraw};
use crate::running::{end, end_later, let_go, open_beside, slot_at};
use crate::servers::{servers_of, serving_root, slot, version, was_sent, workspace, workspace_or_new};
use crate::{
    actions, build_tags, checks, complete, decorate, hover, kept, navigate, occurrences, outline, project_symbols,
    signature, status,
};

/// An editor opened, or its file got a new name: it is opened on the server of its language.
pub fn opened(view: &dyn Editor) {
    opened_in(&state_of(view), view);
}

/// Opens `view` on its server, as `opened` does, with the crate's `state` at hand.
pub(crate) fn opened_in(state: &LspState, view: &dyn Editor) {
    // A large file goes to no server: its text would be sent and held there whole.
    let path = view
        .document()
        .path()
        .filter(|_| !view.document().is_large())
        .map(Path::to_path_buf);
    let servers = servers_of(state, view);
    let before = slots_of(view);
    let previous = view.lsp().borrow_mut().uri.take();
    if let Some(previous) = previous {
        for (_, server, _) in &servers {
            server.close(&previous);
        }
    }
    release(state, view);
    view.lsp().borrow_mut().slot = None;
    view.lsp().borrow_mut().companions.clear();
    serve(state, view, path);
    let now = slots_of(view);
    if !before.is_empty() && before.first() != now.first() {
        withdraw(state, view);
    }
    for gone in before.into_iter().filter(|id| !now.contains(id)) {
        decorate::set_diagnostics_from(view, gone, &[]);
    }
}

/// The slots `view` uses, the main one first.
fn slots_of(view: &dyn Editor) -> Vec<u64> {
    let view_state = view.lsp().borrow();
    let beside = view_state.companions.iter().map(|(id, _)| *id);
    view_state.slot.into_iter().chain(beside).collect()
}

/// Opens `view`, whose file is `path` and which uses no server yet, on the servers of its file.
fn serve(state: &LspState, view: &dyn Editor, path: Option<PathBuf>) {
    let Some((path, (language, language_id))) = path.and_then(|p| language_in(state, view).map(|l| (p, l))) else {
        status::refresh_in(state, view);
        return;
    };
    let Some(root) = serving_root(view) else {
        status::refresh_in(state, view);
        return;
    };
    let workspace = workspace_or_new(state, &root);
    let Some(slot) = slot_for(state, &workspace, &language, &path) else {
        status::refresh_in(state, view);
        return;
    };
    {
        let mut view_state = view.lsp().borrow_mut();
        view_state.slot = Some(slot.id);
        view_state.uri = Some(uri::from_path(&path));
    }
    if let State::Running(server) = &*slot.state.borrow() {
        let text = view.document().text().clone();
        server.open(&uri::from_path(&path), &language_id, version(view), text);
    }
    open_companions(state, view, &workspace, &path, &language_id);
    crate::install::opened(state, view, &root, &path, &language, &follower(state));
    checks::opened(state, view, &root, &path);
    status::refresh_in(state, view);
    view.later(sel!(ideLspRefresh), REFRESH_DELAY);
}

/// Opens `view` on the second servers its file has beside the main one, started if new.
fn open_companions(state: &LspState, view: &dyn Editor, workspace: &Rc<Workspace>, path: &Path, language_id: &str) {
    if !path.starts_with(&workspace.root) {
        return;
    }
    let follower = follower(state);
    for (language, language_id) in beside(state, &workspace.root, path, first_line(view).as_deref(), language_id) {
        open_beside(state, view, workspace, path, (&language, &language_id), &follower);
    }
    let copy = host::copy_of(&workspace.root).is_some();
    let companions = ide_lsp::companions(path, &workspace.root, &choices(&workspace.root));
    for companion in companions
        .into_iter()
        .filter(|companion| !copy || ide_lsp::runs_in_copy(companion))
    {
        open_beside(state, view, workspace, path, (&companion, language_id), &follower);
    }
}

/// The slot that serves `path`: within the folder the one of its project root, started if new; outside, as for a
/// library's source a definition led to, an existing one of the language, since nothing starts outside the folder.
fn slot_for(state: &LspState, workspace: &Rc<Workspace>, language: &Language, path: &Path) -> Option<Rc<Slot>> {
    if !path.starts_with(&workspace.root) {
        return workspace
            .slots
            .borrow()
            .iter()
            .find(|s| s.language == *language)
            .cloned();
    }
    let root = ide_lsp::root(language, path, &workspace.root);
    Some(slot_at(state, workspace, language, root, &follower(state)).0)
}

/// An edit of `view`'s document: passed on to its server at once, as the protocol's incremental change.
pub fn changed(view: &dyn Editor, change: &Change) {
    {
        let mut state = view.lsp().borrow_mut();
        decorate::shift(&mut state, change);
        complete::stops::shift(&mut state, change);
        outline::shift(&mut state, change);
    }
    occurrences::edited(view, change);
    let state = state_of(view);
    navigate::forget(&state, view);
    let servers = servers_of(&state, view);
    for (_, server, uri) in &servers {
        let event = TextDocumentContentChangeEvent {
            range: Some(text::change_range(change)),
            range_length: None,
            text: change.text.clone(),
        };
        if let Err(error) = server.change(uri, version(view), &[event]) {
            ide_ui_common::diag::report("telling the language server about an edit", error);
        }
    }
    if !servers.is_empty() {
        view.later(sel!(ideLspRefresh), REFRESH_DELAY);
    }
    actions::moved(&state, view);
    if !view.lsp().borrow().marks.is_empty() || !view.lsp().borrow().tokens.is_empty() {
        view.later(sel!(ideDecorate), 0.0);
    }
    hover::dismiss(view);
}

/// The watcher of the window of `folder` saw `files` change: each running server hears of those it watches, which
/// are picked off the main thread.
pub fn files_changed(
    state: &LspState,
    folder: &Path,
    files: &std::sync::Arc<std::collections::BTreeMap<PathBuf, ide_project::FileChange>>,
) {
    let Some(workspace) = workspace(state, folder) else {
        return;
    };
    build_tags::files_changed(&workspace, folder, files);
    kept::refresh(state, &workspace, files);
    checks::files_changed(state, folder, files);
    for slot in workspace.slots.borrow().iter() {
        if let State::Running(server) = &*slot.state.borrow() {
            was_sent(
                "telling the language server about changed files",
                server.files_changed(files.clone()),
            );
        }
    }
}

/// The watcher of the window of `folder` missed what changed (`WatchEvent::Rescan`): its servers hear of every file
/// below it as changed, as they hear of single changes; the files are listed off the main
/// thread.
pub fn rescanned(state: &LspState, folder: &Path) {
    let (way, root) = (state.way(), folder.to_path_buf());
    let listed = ide_core::thread::detach("listing files for the language servers", move || {
        let Some(files) = ide_project::file_list::files(&root, &ide_core::Cancel::new()) else {
            return;
        };
        let changes: BTreeMap<PathBuf, ide_project::FileChange> = files
            .iter()
            .map(|file| (root.join(file), ide_project::FileChange::Changed))
            .collect();
        let changes = std::sync::Arc::new(changes);
        way.soon(move |state| files_changed(state, &root, &changes));
    });
    if let Err(unstarted) = listed {
        ide_ui_common::diag::report("listing files for the language servers", unstarted.error);
    }
}

/// `view` was saved: its servers hear of it, and the checker its project configures runs.
pub fn saved(view: &dyn Editor) {
    saved_unchecked(view);
    checks::saved(&state_of(view), view);
}

/// `view` was saved while the user goes on typing: its servers hear of it, and no checker runs.
pub fn saved_unchecked(view: &dyn Editor) {
    let state = state_of(view);
    for (_, server, uri) in servers_of(&state, view) {
        server.save(&uri);
    }
}

pub fn closed(view: &dyn Editor) {
    let state = state_of(view);
    for (_, server, uri) in servers_of(&state, view) {
        server.close(&uri);
    }
    release(&state, view);
    state.formatting.forget(view.lsp().borrow().serial);
    state.joints.closed(view.serial());
    navigate::forget(&state, view);
    complete::dismiss_for(&state.completion, view);
    hover::dismiss(view);
    signature::dismiss_for(&state.signature_help, view);
}

/// The user trusts `root` now: its editors get their servers.
pub fn trust_changed(root: &Path) {
    for view in host::all_editors() {
        if view.project_root().as_deref() == Some(root) {
            opened_in(&state_of(&*view), &*view);
        }
    }
}

/// The window of `root` closed: its servers stop and installations into it end.
pub fn window_closed(state: &LspState, root: &Path) {
    checks::give_up(state, |_, folder| folder == root);
    let Some(workspace) = workspace(state, root) else {
        return;
    };
    let mut ended = Vec::new();
    for slot in workspace.slots.borrow().iter() {
        if let State::Running(server) = &*slot.state.borrow() {
            ended.push(server.clone());
        }
        end(state, slot);
    }
    let_go(root, ended);
    state.lsp_workspaces.workspaces.borrow_mut().retain(|w| w.root != root);
    state.packaged.extras.borrow_mut().remove(root);
    project_symbols::forget(&state.server_leases, root);
}

/// `view` no longer uses its slot: the slot goes once no editor has used it for `IDLE_STOP` and no lease holds it.
fn release(state: &LspState, view: &dyn Editor) {
    let Some(root) = view.project_root() else {
        return;
    };
    for id in slots_of(view) {
        let Some(slot) = slot(state, &root, id) else { continue };
        let mut hold = slot.hold.get();
        hold.release(std::time::Instant::now());
        slot.hold.set(hold);
        end_later(state, &root, &slot);
    }
}
