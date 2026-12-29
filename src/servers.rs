//! The servers on other machines this Mac is a client of (docs/phase-25.md, E385): "Server hinzufügen …" connects a
//! machine over ssh, installs the server there where it has none, and keeps the machine in the app's list without
//! making a workspace; the workspaces panel then lists that server's workspaces under its name. Its workspaces are made
//! there, and a copy on this Mac only once one is first shown (E207).

pub(crate) mod kept;
mod open;

use std::rc::Rc;
use std::sync::Arc;

use ide_core::explain::Explained;
use ide_remote::{Connection, Target};
use ide_server::Client;
use ide_servers::added::{self, Kept, Lost};
use ide_servers::connect::{self, Heard};
use ide_wire::{Call, NewWorkspace, Reply, WorkspaceEntry};
use splat_i18n::t;

use crate::window::AppContext;
use crate::window::Back;
use crate::window::WindowController;

pub(crate) use open::{create_in, open_entry, pick_folder};

fn keep(cx: &AppContext) {
    if let Err(error) = added::store(cx.servers()) {
        crate::diag::report("keeping the added servers", error);
    }
}

/// Connects the servers the user added, as the app starts.
pub(crate) fn launched(cx: &AppContext) {
    for kept in added::stored() {
        attach(cx, kept);
    }
}

/// Asks for a machine in a sheet of `controller`'s window and adds its server.
pub(crate) fn ask_to_add(controller: &WindowController) {
    let Some(window) = controller.window() else { return };
    let back = controller.context().back();
    controller
        .context()
        .remotes()
        .ask(&window, None, move |target, password| {
            back.with(|cx| {
                if !password.is_empty() {
                    cx.remotes().keep_password(&target, &password);
                }
                add(cx, target);
            });
        });
}

/// Adds the server on `target`'s machine, the folder of `target` left aside, and connects it.
pub(crate) fn add(cx: &AppContext, target: Target) {
    let target = Target {
        folder: String::new(),
        ..target
    };
    if cx.servers().target(&target.account()).is_some() {
        return;
    }
    attach(cx, Kept { target, server: None });
    keep(cx);
}

/// Forgets the added server `key`, whose workspaces stay on it, and which the iPhones are handed no longer.
pub(crate) fn remove(cx: &AppContext, key: &str) {
    cx.servers().remove(key);
    keep(cx);
    if let Some(parts) = cx.server().hears.get() {
        parts.added_changed(cx, key);
    }
    crate::companion::grant::removed(cx, key);
    ide_ui_settings::forget_kept(cx.settings(), key);
    crate::server_workspaces::refresh_panels(cx);
}

fn attach(cx: &AppContext, kept: Kept) {
    let (key, target) = (kept.target.account(), kept.target.clone());
    cx.servers().attach(kept);
    let connection = cx.remotes().connection_to(&target);
    start(cx.back(), key, connection);
    crate::server_workspaces::refresh_panels(cx);
}

/// Connects server `key` through `connection` in the background and tells the app on the main thread.
fn start(back: Back, key: String, connection: Arc<Connection>) {
    let spawned = ide_ui_common::util::spawn("server-attach", move || {
        let client = connect::reach(&connection, ide_ui_remote::carried_server, ide_product::VERSION)
            .map(|client| hear(client, &back, &key));
        ide_core::main_thread::main_soon(move || {
            back.with(|cx| reached(cx, &key, client));
        });
    });
    if let Err(error) = spawned {
        ide_core::diag::report("server", format!("cannot connect an added server: {}", error.0));
    }
}

/// Connects server `key` anew beside the connection it has, which gives way: a server says only at the beginning what it
/// offers.
pub(crate) fn renew(cx: &AppContext, key: &str) {
    if let Some(target) = cx.servers().target(key) {
        start(cx.back(), key.to_owned(), cx.remotes().connection_to(&target));
    }
}

/// Keeps the id by which other servers know server `key`.
pub(crate) fn know(cx: &AppContext, key: &str, id: &str) {
    if cx.servers().know(key, id) {
        keep(cx);
    }
}

/// Has `client` tell the app when the list of server `key` or something of an add-on changed, or the connection ended,
/// after which the app tries again a while later.
fn hear(client: Client, back: &Back, key: &str) -> Arc<Client> {
    let (back, key) = (back.clone(), key.to_owned());
    let client = Arc::new(client);
    let own = Arc::downgrade(&client);
    connect::listen(&client, move |heard| {
        let (back, key, own) = (back.clone(), key.clone(), own.clone());
        ide_core::main_thread::main_soon(move || {
            back.with(|cx| match heard {
                Heard::ListChanged => crate::server_workspaces::read_added(cx, &key),
                Heard::Addon(event) => {
                    if let Some(parts) = cx.server().hears.get() {
                        parts.added_heard(cx, &key, &event);
                    }
                }
                Heard::Ended if cx.servers().is_replaced(&key, &own) => {}
                Heard::Ended => reached(
                    cx,
                    &key,
                    Err(Explained(t("Die Verbindung wurde getrennt.").to_owned()).into()),
                ),
            });
        });
    });
    client
}

/// The connection to server `key` was made, or failed with `failure`.
fn reached(cx: &AppContext, key: &str, client: Result<Arc<Client>, Lost>) {
    if let Ok(client) = &client {
        let key = key.to_owned();
        crate::server_agents::follow_health(cx, client, move |cx, client| cx.servers().let_go(&key, &client));
    }
    if cx.servers().reached(key, client) {
        crate::server_workspaces::read_added(cx, key);
    } else {
        let (back, key) = (cx.back(), key.to_owned());
        ide_core::main_thread::main_after(connect::AGAIN, move || {
            back.with(|cx| again(cx, &key));
        });
    }
    crate::server_workspaces::refresh_panels(cx);
    if let Some(parts) = cx.server().hears.get() {
        parts.added_changed(cx, key);
    }
}

/// Connects server `key` once more, if it is still added and not connected.
fn again(cx: &AppContext, key: &str) {
    let Some(target) = cx.servers().again(key) else { return };
    let connection = cx.remotes().connection_to(&target);
    start(cx.back(), key.to_owned(), connection);
}

/// Makes `new` on server `key` and hands on the workspace, or tells the user why there is none.
pub(crate) fn create(
    cx: &AppContext,
    key: &str,
    new: NewWorkspace,
    then: impl FnOnce(&Rc<AppContext>, WorkspaceEntry) + 'static,
) {
    let server = key.to_owned();
    crate::server_workspaces::ask_on(
        cx,
        Some(server.clone()),
        Call::CreateWorkspace(new),
        move |cx, answer| {
            if let Some(entry) = created(answer) {
                crate::server_workspaces::read_added(cx, &server);
                then(cx, entry);
            }
        },
    );
}

/// The workspace a server made, after telling the user why there is none.
fn created(answer: Result<Reply, crate::server_workspaces::Failure>) -> Option<WorkspaceEntry> {
    let failure = match answer {
        Ok(Reply::Workspace(entry)) => return Some(entry),
        Ok(other) => crate::server_workspaces::Failure::unexpected(&other),
        Err(failure) => failure,
    };
    crate::server_workspaces::failed(t("Der Arbeitsbereich ließ sich nicht anlegen"), &failure);
    None
}

#[cfg(test)]
mod tests;

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
