//! The workspaces of this Mac's server as the app shows them (docs/phase-25.md, E378–E388): the server owns the list,
//! the app reads it, asks the server for every change, and keeps the list it read last for while the server does not
//! answer, when it shows it without offering changes (E384). A window belongs to the listed workspace of its folder,
//! which the server keeps once per folder.

mod asks;
mod change;
mod migrate;
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_servers::listed::Taken;
use ide_wire::{Call, Event, NewWorkspace, Reply, WorkspaceEntry, WorkspaceList};
use splat_i18n::t;

use crate::context::AppContext;
use crate::server_link::Connection;

pub(crate) use asks::{Asks, ask_on};
pub(crate) use change::{listed_as, move_to, remove_closed, remove_listed, remove_on, rename, revoke, trust};
pub(crate) use ide_servers::failure::Failure;

/// The list of this Mac's server, whose folders the disk resolves off the main thread.
pub(crate) type Lists = ide_servers::listed::Lists<Disk>;

/// Resolves the links of folders on a lane of its own.
#[derive(Default)]
pub(crate) struct Disk(ide_ui_common::disk::RealPaths);

impl ide_servers::listed::Resolve for Disk {
    fn resolve(&self, folder: &Path) -> PathBuf {
        self.0.resolve(folder)
    }
}

/// Reads the list the server gave last, for the launch before the server answers.
pub(crate) fn load(cx: &AppContext) {
    cx.server_workspaces().load(migrate::done());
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
    cx.server_workspaces().connected(!keeps_none(cx));
    read(cx);
}

/// The server went away: the list stays as it was, without changes until it is back.
pub(crate) fn disconnected(cx: &AppContext) {
    cx.server_workspaces().disconnected();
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
    let Some((_, connection)) = Connection::open(cx) else {
        return;
    };
    asks::ask(cx, Call::Workspaces, move |cx, answer| {
        if let Ok(Reply::Workspaces(list)) = answer {
            connection.apply(cx, |cx| took(cx, list));
        }
    });
}

/// The server gave `list`: the app keeps it, closes the windows of workspaces another client removed, and lists the
/// others anew.
fn took(cx: &Rc<AppContext>, list: WorkspaceList) {
    let lists = cx.server_workspaces();
    let Taken { first, gone, lost } = lists.take(list);
    if let Err(error) = lists.store() {
        crate::diag::report("keeping the server's workspaces", error);
    }
    // The windows of a server that lost its list go onto it again instead of closing.
    if lists.is_migrated() && !lost {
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
    let lists = cx.server_workspaces();
    let folder = lists.resolved(&entry.folder);
    if lists.is_opening(&folder) {
        return;
    }
    let windows = cx.windows().all();
    let shown = (windows.iter()).filter(|w| {
        !w.is_closed()
            && crate::window::remote_of(w).is_none()
            && w.folder()
                .project()
                .is_some_and(|project| lists.resolved(&project) == folder)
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
    let windows = cx.windows().all();
    let open = (windows.iter())
        .filter(|w| !w.is_closed() && crate::window::remote_of(w).is_none())
        .filter_map(|w| w.folder().project());
    cx.server_workspaces().others(open.chain(coming.iter().cloned()))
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
    let folder = cx.server_workspaces().resolved(folder);
    cx.server_workspaces().open(folder.clone());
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
        cx.server_workspaces().opened(&folder);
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
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    ide_ui_common::alert::Alert::new(mtm, what)
        .warning()
        .informative(&failure.to_string())
        .button(t("OK"), ide_ui_common::alert::Role::Plain)
        .run_modal();
}
