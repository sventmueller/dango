//! What the user changes about a listed workspace, which the server does: removing it, with a question when terminals
//! or agents still run in it; renaming and moving it at the revision the app read, once more after another client
//! changed the list first; and trusting its folder (E22).

use std::path::Path;
use std::rc::Rc;

use ide_ui_common::alert::{Alert, Role, first};
use ide_wire::{Call, Reply, refusal};
use splat_i18n::{t, tf};

use super::{Failure, asks, failed_in, read, refresh_panels};

/// How long the server may take to end the terminals of a closed window before it is asked to remove its workspace.
const SETTLE: std::time::Duration = std::time::Duration::from_secs(1);
use crate::context::AppContext;
use crate::window::WindowController;

/// The server's workspace `target` shows: an added server's key, none for this Mac's, and the id there.
pub(crate) fn listed_as(target: &WindowController) -> Option<(Option<String>, String)> {
    if let Some((server, id)) = crate::window::workspaces::server_of(target) {
        return Some((Some(server), id));
    }
    let folder = target
        .folder()
        .project()
        .filter(|_| crate::window::remote_of(target).is_none())?;
    let entry = target.context().server_workspaces().entry_of(&folder)?;
    Some((None, entry.id))
}

/// The window of workspace `id` closed to remove it: the server takes it off its list a moment later, once the
/// window's terminals ended there, and asks first about what else still runs in it.
pub(crate) fn remove_closed(cx: &AppContext, server: Option<String>, id: String) {
    let entry = match server.as_deref() {
        Some(key) => cx.servers().entry(key, &id),
        None => cx.server_workspaces().entry(&id),
    };
    hide(cx, server.as_deref(), &id);
    let back = cx.back();
    ide_core::main_thread::main_after(SETTLE, move || {
        back.with(|cx| {
            // Opened again meanwhile, the folder is the same workspace on the server, which has to stay.
            let opening =
                |entry: &ide_wire::WorkspaceEntry| server.is_none() && cx.server_workspaces().is_opening(&entry.folder);
            if entry.is_some_and(|entry| opening(&entry) || reopened(cx, server.as_deref(), &entry)) {
                reread(cx, server.as_deref());
            } else {
                send_remove(cx, server, id, false);
            }
        });
    });
}

/// Whether a window shows the folder of `entry` again, a workspace of `server` or of this Mac's.
fn reopened(cx: &AppContext, server: Option<&str>, entry: &ide_wire::WorkspaceEntry) -> bool {
    cx.windows().all().iter().filter(|w| !w.is_closed()).any(|window| {
        match (server, crate::window::remote_of(window)) {
            (Some(key), Some(remote)) => {
                let target = remote.target();
                target.account() == key
                    && (target.folder == entry.shown || std::path::Path::new(&target.folder) == entry.folder)
            }
            (None, None) => window
                .folder()
                .project()
                .is_some_and(|folder| super::resolved(&folder) == super::resolved(&entry.folder)),
            _ => false,
        }
    })
}

/// Removes listed workspace `id`, which has no window, from the server.
pub(crate) fn remove_listed(cx: &AppContext, id: String) {
    send_remove(cx, None, id, false);
}

/// Removes workspace `id` of the added server `server`, which has no window here, from it.
pub(crate) fn remove_on(cx: &AppContext, server: Option<String>, id: String) {
    send_remove(cx, server, id, false);
}

fn send_remove(cx: &AppContext, server: Option<String>, id: String, stop: bool) {
    hide(cx, server.as_deref(), &id);
    let call = Call::RemoveWorkspace { id: id.clone(), stop };
    asks::ask_on(cx, server.clone(), call, move |cx, answer| match answer {
        Ok(Reply::Done) => reread(cx, server.as_deref()),
        Err(Failure::Refused(why)) if why.is(refusal::IN_USE) => {
            ask_to_stop(
                cx,
                server,
                id,
                &why.detail::<Vec<String>>(refusal::WORK).unwrap_or_default(),
            );
        }
        Ok(other) => {
            reread(cx, server.as_deref());
            failed_in(
                cx,
                t("Der Arbeitsbereich ließ sich nicht entfernen"),
                &Failure::unexpected(&other),
            );
        }
        Err(failure) => {
            reread(cx, server.as_deref());
            failed_in(cx, t("Der Arbeitsbereich ließ sich nicht entfernen"), &failure);
        }
    });
}

/// Leaves workspace `id` out of the lists at once, which the server's answer then confirms or puts back.
fn hide(cx: &AppContext, server: Option<&str>, id: &str) {
    match server {
        Some(key) => cx.servers().forget(key, id),
        None => cx.server_workspaces().forget(id),
    }
    refresh_panels(cx);
}

fn reread(cx: &AppContext, server: Option<&str>) {
    match server {
        Some(key) => crate::servers::read(cx, key),
        None => read(cx),
    }
}

/// Asks, on the window in front, whether the terminals and agents in `running` may end so the workspace goes.
fn ask_to_stop(cx: &Rc<AppContext>, server: Option<String>, id: String, running: &[String]) {
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let alert = Alert::new(mtm, t("Im Arbeitsbereich läuft noch etwas"))
        .warning()
        .informative(&tf("Beim Entfernen enden: {}.", &[&running.join(", ")]))
        .button(t("Beenden und entfernen"), Role::Destructive)
        .button(t("Abbrechen"), Role::CancelOnEscape);
    let back = cx.back();
    let answered = move |response| {
        back.with(|cx| {
            if first(response) {
                send_remove(cx, server, id, true);
            } else {
                reread(cx, server.as_deref());
            }
        });
    };
    match crate::window::frontmost_in(cx, mtm).and_then(|front| front.window()) {
        Some(window) => alert.sheet(&window, answered),
        None => answered(alert.run_modal()),
    }
}

/// Gives listed workspace `id` the name `name`, its folder's when empty.
pub(crate) fn rename(cx: &AppContext, id: &str, name: &str) {
    let Some(entry) = cx.server_workspaces().entry(id) else {
        return;
    };
    let name = match name.trim() {
        "" => crate::window::folder_name(&entry.folder),
        name => name.to_owned(),
    };
    let mut noted = entry.clone();
    noted.name.clone_from(&name);
    cx.server_workspaces().note(noted);
    let mut renaming = cx.server_workspaces().renaming.borrow_mut();
    if let Some(next) = renaming.get_mut(id) {
        *next = Some(name);
        return;
    }
    renaming.insert(id.to_owned(), None);
    drop(renaming);
    send_name(cx, id.to_owned(), name);
}

/// Sends the name of workspace `id`, then the one the user gave while the server answered, if any.
fn send_name(cx: &AppContext, id: String, name: String) {
    let asked = id.clone();
    let call = move |revision| Call::RenameWorkspace {
        id: asked.clone(),
        name: name.clone(),
        revision,
    };
    let done = Box::new(move |cx: &AppContext| {
        let next = cx.server_workspaces().renaming.borrow_mut().remove(&id).flatten();
        if let Some(next) = next {
            cx.server_workspaces().renaming.borrow_mut().insert(id.clone(), None);
            send_name(cx, id, next);
        }
    });
    at_revision(cx, cx.server_workspaces().revision(), Box::new(call), true, done);
}

/// Puts listed workspace `id` before `before`, or after `after` when `before` is none, in the server's order.
pub(crate) fn move_to(cx: &AppContext, id: &str, after: Option<&str>, before: Option<&str>) {
    let ids: Vec<String> = cx.server_workspaces().entries().into_iter().map(|e| e.id).collect();
    let Some(to) = place(&ids, id, after, before) else {
        return;
    };
    let id = id.to_owned();
    let call = move |revision| Call::MoveWorkspace {
        id: id.clone(),
        to,
        revision,
    };
    at_revision(
        cx,
        cx.server_workspaces().revision(),
        Box::new(call),
        true,
        Box::new(|_| {}),
    );
}

/// The place `to` that [`Call::MoveWorkspace`] takes to put `id` right before `before`, else right after `after`,
/// among `ids` without it; `None` when `id` is not among them.
pub(crate) fn place(ids: &[String], id: &str, after: Option<&str>, before: Option<&str>) -> Option<usize> {
    if !ids.iter().any(|known| known == id) {
        return None;
    }
    let others: Vec<&String> = ids.iter().filter(|known| *known != id).collect();
    let at = |wanted: &str| others.iter().position(|known| *known == wanted);
    Some(match (before.and_then(at), after.and_then(at)) {
        (Some(before), _) => before,
        (None, Some(after)) => after + 1,
        (None, None) => others.len(),
    })
}

type AtRevision = Box<dyn Fn(u64) -> Call>;
type Answered = Box<dyn FnOnce(&AppContext)>;

/// Sends `call` at `revision`; when another client changed the list first, reads it and tries once more at its
/// revision; `done` runs once the server answered for good.
fn at_revision(cx: &AppContext, revision: u64, call: AtRevision, again: bool, done: Answered) {
    asks::ask(cx, call(revision), move |cx, answer| match answer {
        Err(Failure::Refused(why)) if why.is(refusal::OUTDATED) => {
            read(cx);
            match why.detail(refusal::REVISION).filter(|_| again) {
                Some(now) => at_revision(cx, now, call, false, done),
                None => done(cx),
            }
        }
        Ok(Reply::Done) => {
            read(cx);
            done(cx);
        }
        Ok(other) => {
            done(cx);
            failed_in(
                cx,
                t("Die Liste der Arbeitsbereiche ließ sich nicht ändern"),
                &Failure::unexpected(&other),
            );
        }
        Err(failure) => {
            read(cx);
            done(cx);
            failed_in(cx, t("Die Liste der Arbeitsbereiche ließ sich nicht ändern"), &failure);
        }
    });
}

/// Trusts `folder` through the server when it is a listed workspace's, else on this Mac, then runs `then`.
pub(crate) fn trust(cx: &Rc<AppContext>, folder: &Path, then: impl FnOnce(&Rc<AppContext>) + 'static) {
    let Some(entry) = cx.server_workspaces().entry_of(folder) else {
        crate::project::trust(folder);
        then(cx);
        return;
    };
    let folder = folder.to_path_buf();
    let call = Call::TrustWorkspace {
        id: entry.id,
        trusted: true,
    };
    asks::ask(cx, call, move |cx, answer| {
        // The server writes the same trust store, so a server that is gone leaves it to the app.
        if !matches!(answer, Ok(Reply::Done)) {
            crate::project::trust(&folder);
        }
        then(cx);
    });
}

/// Takes back the trust in listed workspace `id`'s folder, as one the iPhone gave.
pub(crate) fn revoke(cx: &AppContext, id: String) {
    asks::ask(
        cx,
        Call::TrustWorkspace { id, trusted: false },
        |cx, answer| match answer {
            Ok(Reply::Done) => read(cx),
            Ok(other) => failed_in(
                cx,
                t("Das Vertrauen ließ sich nicht entziehen"),
                &Failure::unexpected(&other),
            ),
            Err(failure) => failed_in(cx, t("Das Vertrauen ließ sich nicht entziehen"), &failure),
        },
    );
}
