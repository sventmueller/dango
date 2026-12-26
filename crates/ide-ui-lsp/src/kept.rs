//! Files a workspace edit wrote while no editor showed them stay open on the servers of their language, as other
//! editors keep them: clangd finds references in closed files only in its background index, which never sees a change
//! on disk, so renaming twice missed every closed file. A later change on disk replaces the text the servers hold.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ide_core::diag;
use ide_core::small_file::{self, Links};
use ide_lsp::{Server, uri};
use ide_project::FileChange;
use ide_ui_common::util::main_soon;

use crate::held::servers::{State, Workspace};
use crate::languages::language_of;
use crate::state::State as LspState;

/// The largest file read again for its servers; a larger one closes there.
const LARGEST: u64 = 16 << 20;

/// The running servers of `workspace` for the language of `path`, each with the document's language id.
fn servers_for(state: &LspState, workspace: &Workspace, path: &Path) -> Vec<(Server, String)> {
    let Some((language, id)) = language_of(state, path) else {
        return vec![];
    };
    workspace
        .slots
        .borrow()
        .iter()
        .filter(|slot| slot.language == language && path.starts_with(&slot.root))
        .filter_map(|slot| match &*slot.state.borrow() {
            State::Running(server) => Some((server.clone(), id.clone())),
            _ => None,
        })
        .collect()
}

/// `files`, each with the text it was written with, stay open on the servers of their language, unless an editor
/// holds one there.
pub(crate) fn keep(state: &LspState, workspace: &Workspace, files: &[(PathBuf, String)]) {
    for (path, text) in files {
        let uri = uri::from_path(path);
        for (server, id) in servers_for(state, workspace, path) {
            if server.is_open(&uri) && !server.is_borrowed(&uri) {
                continue;
            }
            server.close_borrowed(&uri);
            server.open_borrowed(&uri, &id, text);
        }
    }
}

/// The watcher saw `files` change: those the servers of `workspace` hold without an editor are read again off the main
/// thread and replaced, or closed once they are gone.
pub(crate) fn refresh(state: &LspState, workspace: &Workspace, files: &BTreeMap<PathBuf, FileChange>) {
    let mut held = vec![];
    for path in files.keys() {
        let servers = servers_for(state, workspace, path);
        if servers.is_empty() {
            continue;
        }
        let uri = uri::from_path(path);
        for (server, id) in servers {
            if server.is_borrowed(&uri) {
                held.push((path.clone(), server, id));
            }
        }
    }
    if held.is_empty() {
        return;
    }
    let read = move || {
        held.into_iter()
            .map(|(path, server, id)| {
                let read = small_file::read_to_string(&path, LARGEST, Links::Follow);
                let text = diag::unless_missing("reading a file the language servers hold", &path, read);
                (path, server, id, text)
            })
            .collect::<Vec<_>>()
    };
    let queued = ide_core::lane::DISK.ask(read, |read| {
        main_soon(move || {
            for (path, server, id, text) in read.unwrap_or_default() {
                let uri = uri::from_path(&path);
                if !server.is_borrowed(&uri) || server.text(&uri) == text {
                    continue;
                }
                server.close_borrowed(&uri);
                if let Some(text) = text {
                    server.open_borrowed(&uri, &id, &text);
                }
            }
        });
    });
    if let Err(refused) = queued {
        ide_ui_common::diag::report("reading files the language servers hold", format!("{refused:?}"));
    }
}
