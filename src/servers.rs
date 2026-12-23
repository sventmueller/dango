//! The servers on other machines this Mac is a client of (docs/phase-25.md, E385): "Server hinzufügen …" connects a
//! machine over ssh, installs the server there where it has none, and keeps the machine in the app's list without
//! making a workspace; the workspaces panel then lists that server's workspaces under its name. Its workspaces are made
//! there, and a copy on this Mac only once one is first shown (E207).

mod open;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use ide_core::explain::Explained;
use ide_remote::{Connection, Target};
use ide_server::Client;
use ide_servers::added::{self, Lost};
use ide_servers::connect::{self, Heard};
use ide_wire::{Call, NewWorkspace, Reply, WorkspaceEntry};
use splat_i18n::t;

use crate::context::AppContext;
use crate::leitstand::Back;
use crate::window::WindowController;

pub(crate) use ide_servers::added::{Mismatch, Reach, Servers};
pub(crate) use open::{create_in, open_entry};

/// The sheet that picks a new workspace's folder on an added server, while it shows.
#[derive(Default)]
pub(crate) struct Browsing(RefCell<Option<objc2::rc::Retained<ide_ui_workspaces::browse::FolderBrowser>>>);

fn keep(cx: &AppContext) {
    if let Err(error) = added::store(cx.servers()) {
        crate::diag::report("keeping the added servers", error);
    }
}

/// Connects the servers the user added, as the app starts.
pub(crate) fn launched(cx: &AppContext) {
    for kept in added::stored() {
        attach(cx, kept.target);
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
    attach(cx, target);
    keep(cx);
}

/// Forgets the added server `key`, whose workspaces stay on it, and which the iPhones are handed no longer.
pub(crate) fn remove(cx: &AppContext, key: &str) {
    cx.servers().remove(key);
    keep(cx);
    crate::companion::grant::removed(cx, key);
    crate::server_workspaces::refresh_panels(cx);
}

fn attach(cx: &AppContext, target: Target) {
    let key = target.account();
    cx.servers().attach(target.clone());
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
            back.with(|cx| reached(cx, &key, client.map(Arc::new)));
        });
    });
    if let Err(error) = spawned {
        ide_core::diag::report("server", format!("cannot connect an added server: {}", error.0));
    }
}

/// Has `client` tell the app when the list of server `key` changed or the connection ended, after which the app tries
/// again a while later.
fn hear(client: Client, back: &Back, key: &str) -> Client {
    let (back, key) = (back.clone(), key.to_owned());
    connect::listen(&client, move |heard| {
        let (back, key) = (back.clone(), key.clone());
        ide_core::main_thread::main_soon(move || {
            back.with(|cx| match heard {
                Heard::ListChanged => read(cx, &key),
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
        read(cx, key);
    } else {
        let (back, key) = (cx.back(), key.to_owned());
        ide_core::main_thread::main_after(connect::AGAIN, move || {
            back.with(|cx| again(cx, &key));
        });
    }
    crate::server_workspaces::refresh_panels(cx);
}

/// Connects server `key` once more, if it is still added and not connected.
fn again(cx: &AppContext, key: &str) {
    let Some(target) = cx.servers().again(key) else { return };
    let connection = cx.remotes().connection_to(&target);
    start(cx.back(), key.to_owned(), connection);
}

/// Reads the list of server `key` anew.
pub(crate) fn read(cx: &AppContext, key: &str) {
    let Some(client) = cx.servers().client(key) else { return };
    let (back, key) = (cx.back(), key.to_owned());
    crate::server_link::off_main(move || {
        let list = connect::listed(&client);
        ide_core::main_thread::main_soon(move || {
            back.with(|cx| {
                if let Some(list) = list {
                    cx.servers().took(&key, list);
                    crate::server_workspaces::refresh_panels(cx);
                }
            });
        });
    });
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
                read(cx, &server);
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
