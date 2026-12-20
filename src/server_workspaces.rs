//! The workspaces of this Mac's server as the app shows them (docs/phase-25.md, E378–E388): the server owns the list,
//! the app reads it, asks the server for every change, and keeps the list it read last for while the server does not
//! answer, when it shows it without offering changes (E384). A window belongs to the listed workspace of its folder,
//! which the server keeps once per folder.

mod asks;
mod change;
mod migrate;
#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(test)]
mod tests;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_wire::{Call, Event, NewWorkspace, Reply, WorkspaceEntry, WorkspaceList};
use objc2::MainThreadMarker;
use splat_i18n::t;

use crate::context::AppContext;

pub(crate) use asks::{Failure, ask_on};
pub(crate) use change::{listed_as, move_to, remove_closed, remove_listed, remove_on, rename, revoke, trust};
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;

/// The list the server gave last, kept in the app's state.
const KEPT: ide_core::settings::StateKey<WorkspaceList> =
    ide_core::settings::StateKey::new("serverWorkspaces", WorkspaceList::default);

/// Row ids of listed workspaces without a window start here, far from the windows' ids, which count up from one, and
/// from the ids of the workspaces a launch has yet to put back, which count down from the top.
const FIRST_ROW: u64 = 1 << 48;

/// The list of this Mac's server as the app knows it, and what waits for the server's answers.
#[derive(Default)]
pub(crate) struct Lists {
    known: RefCell<WorkspaceList>,
    /// Whether the server answers now; the list is the one it gave last otherwise.
    live: Cell<bool>,
    /// Whether the windows of the record before the server owned the list are on it (E388).
    migrated: Cell<bool>,
    /// Whether they are being put on it now.
    migrating: Cell<bool>,
    /// Whether the next list is the first since the server answered.
    first_read: Cell<bool>,
    asks: asks::Asks,
    /// The row ids of listed workspaces without a window, by their server id.
    rows: RefCell<HashMap<String, u64>>,
    next_row: Cell<u64>,
    /// The workspaces whose renaming the server has yet to answer, with the name the user gave since, which goes
    /// next; one at a time, so that names given in a row arrive in their order.
    renaming: RefCell<HashMap<String, Option<String>>>,
    /// The resolved folders being opened while the server makes them workspaces, which a closed window's removal and
    /// another client's list leave alone.
    opening: RefCell<HashSet<PathBuf>>,
}

impl Lists {
    /// The workspaces in the server's order.
    pub(crate) fn entries(&self) -> Vec<WorkspaceEntry> {
        self.known.borrow().workspaces.clone()
    }

    pub(crate) fn revision(&self) -> u64 {
        self.known.borrow().revision
    }

    /// Whether the server answers, so the list may change.
    pub(crate) fn is_live(&self) -> bool {
        self.live.get()
    }

    /// The listed workspace of `folder`.
    pub(crate) fn entry_of(&self, folder: &Path) -> Option<WorkspaceEntry> {
        let folder = resolved(folder);
        (self.known.borrow().workspaces.iter())
            .find(|entry| resolved(&entry.folder) == folder)
            .cloned()
    }

    /// Whether `folder` is being opened while the server makes it a workspace.
    pub(crate) fn is_opening(&self, folder: &Path) -> bool {
        self.opening.borrow().contains(&resolved(folder))
    }

    pub(crate) fn entry(&self, id: &str) -> Option<WorkspaceEntry> {
        (self.known.borrow().workspaces.iter())
            .find(|entry| entry.id == id)
            .cloned()
    }

    /// The row id of listed workspace `id`, which stays the same while the app runs.
    pub(crate) fn row_id(&self, id: &str) -> u64 {
        let mut rows = self.rows.borrow_mut();
        if let Some(row) = rows.get(id) {
            return *row;
        }
        let row = FIRST_ROW + self.next_row.get();
        self.next_row.set(self.next_row.get() + 1);
        rows.insert(id.to_owned(), row);
        row
    }

    /// The listed workspace of row id `row`.
    pub(crate) fn of_row(&self, row: u64) -> Option<WorkspaceEntry> {
        self.entry(&self.row_key(row)?)
    }

    /// What row id `row` was given for: a listed workspace's id, or an added server's key and its workspace's id on
    /// two lines.
    pub(crate) fn row_key(&self, row: u64) -> Option<String> {
        (self.rows.borrow().iter())
            .find(|(_, known)| **known == row)
            .map(|(id, _)| id.clone())
    }

    /// Takes `entry` in at once, as the server answered a change, before its list says so.
    fn note(&self, entry: WorkspaceEntry) {
        let mut known = self.known.borrow_mut();
        match known.workspaces.iter_mut().find(|known| known.id == entry.id) {
            Some(known) => *known = entry,
            None => known.workspaces.push(entry),
        }
    }

    fn forget(&self, id: &str) {
        self.known.borrow_mut().workspaces.retain(|entry| entry.id != id);
    }

    /// Takes `list` in and gives the ids it no longer holds.
    fn replace(&self, list: WorkspaceList) -> Vec<WorkspaceEntry> {
        let old = std::mem::replace(&mut *self.known.borrow_mut(), list);
        let known = self.known.borrow();
        (old.workspaces.into_iter())
            .filter(|entry| !known.workspaces.iter().any(|now| now.id == entry.id))
            .collect()
    }
}

/// `folder` as the server compares folders, resolved on disk where it exists.
pub(crate) fn resolved(folder: &Path) -> PathBuf {
    folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf())
}

/// Reads the list the server gave last, for the launch before the server answers.
pub(crate) fn load(cx: &AppContext) {
    *cx.server_workspaces().known.borrow_mut() = ide_core::settings::State::load_user().get(&KEPT);
    cx.server_workspaces().migrated.set(migrate::done());
}

/// Whether a launch leaves out the window of `folder` from the last run: the server no longer lists it, as another
/// client removed it while the app was not running; before the record went onto the server, or without a list read
/// once, every window comes back.
pub(crate) fn left_out(cx: &AppContext, folder: &Path) -> bool {
    let lists = cx.server_workspaces();
    lists.migrated.get() && lists.revision() > 0 && lists.entry_of(folder).is_none()
}

/// Whether the server answers but keeps no list of workspaces, so folders open without being on one.
fn keeps_none(cx: &AppContext) -> bool {
    (cx.server().client()).is_some_and(|client| !client.can(ide_wire::capability::WORKSPACES))
}

/// Why the list cannot change now.
pub(crate) fn why_not_live(cx: &AppContext) -> Failure {
    if let Some(why) = cx.server().outdated() {
        return Failure::Refused(why.0.into());
    }
    if keeps_none(cx) {
        let why = t("Der Server bietet keine Arbeitsbereiche an. Aktualisiere den Server.");
        return Failure::Refused(why.into());
    }
    Failure::Unreachable
}

/// The server answers: its list is read, and the windows of the record before it owned the list go onto it once.
pub(crate) fn connected(cx: &AppContext) {
    cx.server_workspaces().live.set(!keeps_none(cx));
    cx.server_workspaces().first_read.set(true);
    read(cx);
}

/// The server went away: the list stays as it was, without changes until it is back.
pub(crate) fn disconnected(cx: &AppContext) {
    cx.server_workspaces().live.set(false);
    refresh_panels(cx);
}

/// Handles `event` if it is about the list, and says whether it was.
pub(crate) fn heard(cx: &AppContext, event: Option<&Event>) -> bool {
    if matches!(event, Some(Event::WorkspacesChanged { .. })) {
        read(cx);
        return true;
    }
    false
}

/// Reads the server's list anew.
pub(crate) fn read(cx: &AppContext) {
    asks::ask_now(cx, Call::Workspaces, |cx, answer| {
        if let Ok(Reply::Workspaces(list)) = answer {
            took(cx, list);
        }
    });
}

/// The server gave `list`: the app keeps it, closes the windows of workspaces another client removed, and lists the
/// others anew.
fn took(cx: &Rc<AppContext>, list: WorkspaceList) {
    let lists = cx.server_workspaces();
    let first = lists.first_read.replace(false);
    let gone = lists.replace(list);
    let kept = lists.known.borrow().clone();
    if let Err(error) = ide_core::settings::State::load_user().set(&KEPT, &kept) {
        crate::diag::report("keeping the server's workspaces", error);
    }
    // A server that comes back with an empty list lost its state rather than had every workspace removed: the
    // windows go onto it again instead of closing.
    let lost = first && !gone.is_empty() && kept.workspaces.is_empty();
    if lists.migrated.get() && !lost {
        for entry in gone {
            closed_elsewhere(cx, &entry);
        }
    } else {
        migrate::start(cx);
    }
    refresh_panels(cx);
    if first {
        crate::server_tabs::follow(cx);
    }
}

/// Closes the windows of `entry`, which is no longer on the server's list, as removing it here would.
fn closed_elsewhere(cx: &AppContext, entry: &WorkspaceEntry) {
    let folder = resolved(&entry.folder);
    if cx.server_workspaces().opening.borrow().contains(&folder) {
        return;
    }
    let windows = cx.windows().all();
    let shown = (windows.iter()).filter(|w| {
        !w.is_closed()
            && crate::window::remote_of(w).is_none()
            && w.folder().project().is_some_and(|project| resolved(&project) == folder)
    });
    for window in shown {
        window.workspace().close_removed();
    }
}

/// Lists the workspaces anew in every window's workspaces panel.
pub(crate) fn refresh_panels(cx: &AppContext) {
    for window in cx.windows().all() {
        if !window.is_closed() {
            window.workspace().refresh_panel();
        }
    }
}

/// The listed workspaces without a window, which the main group's panel lists until one is shown.
pub(crate) fn unopened(cx: &AppContext, coming: &[PathBuf]) -> Vec<WorkspaceEntry> {
    let open: Vec<PathBuf> = (cx.windows().all().iter())
        .filter(|w| !w.is_closed() && crate::window::remote_of(w).is_none())
        .filter_map(|w| w.folder().project())
        .map(|folder| resolved(&folder))
        .collect();
    let coming: Vec<PathBuf> = coming.iter().map(|folder| resolved(folder)).collect();
    (cx.server_workspaces().entries().into_iter())
        .filter(|entry| {
            let folder = resolved(&entry.folder);
            !open.contains(&folder) && !coming.contains(&folder)
        })
        .collect()
}

/// Runs `then` once `folder` is a workspace on the server: at once when the list holds it, else on the main thread's
/// next turn after the server made it, waiting a while for a server that does not answer yet (E384); the main thread
/// never waits for the server (E197). A failure is shown, and `then` does not run. At once as well where the server keeps
/// no list.
pub(crate) fn ensure(cx: &Rc<AppContext>, folder: &Path, then: impl FnOnce(&Rc<AppContext>) + 'static) {
    if cx.server_workspaces().entry_of(folder).is_some() || keeps_none(cx) {
        then(cx);
        return;
    }
    let folder = resolved(folder);
    cx.server_workspaces().opening.borrow_mut().insert(folder.clone());
    let new = NewWorkspace {
        folder: folder.clone(),
        name: None,
        make_folder: false,
        trust: false,
    };
    create(cx, new, move |cx, made| {
        match made {
            Ok(_) => then(cx),
            Err(failure) => failed_in(cx, t("Der Arbeitsbereich ließ sich nicht anlegen"), &failure),
        }
        cx.server_workspaces().opening.borrow_mut().remove(&folder);
    });
}

/// Asks the server to make `new`, and hands on the workspace or why there is none.
pub(crate) fn create(
    cx: &AppContext,
    new: NewWorkspace,
    then: impl FnOnce(&Rc<AppContext>, Result<WorkspaceEntry, Failure>) + 'static,
) {
    asks::ask(cx, Call::CreateWorkspace(new), move |cx, answer| match answer {
        Ok(Reply::Workspace(entry)) => {
            cx.server_workspaces().note(entry.clone());
            refresh_panels(cx);
            then(cx, Ok(entry));
        }
        Ok(other) => then(cx, Err(Failure::unexpected(&other))),
        Err(failure) => then(cx, Err(failure)),
    });
}

/// `failed`, but while the app quits only into the log: the dialog would hold up the quit, which waits for it.
pub(crate) fn failed_in(cx: &AppContext, what: &str, failure: &Failure) {
    if crate::session::is_quitting(cx) {
        ide_core::diag::report("server workspaces", format!("{what}: {failure}"));
    } else {
        failed(what, failure);
    }
}

/// Tells the user that `what` failed and why.
pub(crate) fn failed(what: &str, failure: &Failure) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    ide_ui_common::alert::Alert::new(mtm, what)
        .warning()
        .informative(&failure.to_string())
        .button(t("OK"), ide_ui_common::alert::Role::Plain)
        .run_modal();
}
