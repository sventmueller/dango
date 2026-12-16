//! The windows of the record before the server owned the list go onto it once (E388): each local workspace of the
//! record and each open window's folder is made on the server, which keeps one per folder, so a repeat after a
//! failure makes nothing twice. The record stays as it is: a window finds its workspace by its folder, which the
//! server lists once, and Tapa reads the same record.

use std::path::PathBuf;
use std::rc::Rc;

use ide_core::settings::{State, StateKey};
use ide_wire::NewWorkspace;

use crate::context::AppContext;

/// Set once every workspace of the record is on the server.
const DONE: StateKey<bool> = StateKey::new("workspacesOnServer", || false);

/// Whether the record's workspaces are on the server.
pub(super) fn done() -> bool {
    State::load_user().get(&DONE)
}

/// Makes the record's workspaces on the server, one after the other, unless that runs already.
pub(super) fn start(cx: &Rc<AppContext>) {
    if cx.server_workspaces().migrating.replace(true) {
        return;
    }
    let mut wanted = crate::session::recorded_workspaces();
    for window in cx.windows().all() {
        if window.is_closed() || crate::window::remote_of(&window).is_some() {
            continue;
        }
        if let Some(folder) = window.folder().project()
            && !wanted.iter().any(|(known, _)| *known == folder)
        {
            wanted.push((folder, crate::window::workspaces::name_of(&window)));
        }
    }
    wanted.retain(|(folder, _)| folder.is_dir());
    wanted.reverse();
    next(cx, wanted, true);
}

/// Makes the last of `rest` and then the others; `all` says whether every one so far was made.
fn next(cx: &Rc<AppContext>, mut rest: Vec<(PathBuf, Option<String>)>, all: bool) {
    let Some((folder, name)) = rest.pop() else {
        finished(cx, all);
        return;
    };
    if cx.server_workspaces().entry_of(&folder).is_some() {
        next(cx, rest, all);
        return;
    }
    let new = NewWorkspace {
        folder,
        name,
        make_folder: false,
        trust: false,
    };
    super::create(cx, new, move |cx, made| {
        if let Err(failure) = &made {
            crate::diag::report("putting a workspace on the server", failure);
        }
        next(cx, rest, all && made.is_ok());
    });
}

fn finished(cx: &AppContext, all: bool) {
    let lists = cx.server_workspaces();
    lists.migrating.set(false);
    if all {
        if let Err(error) = State::load_user().set(&DONE, &true) {
            crate::diag::report("noting the workspaces are on the server", error);
        }
        lists.migrated.set(true);
    }
    super::refresh_panels(cx);
}
