//! The servers on other machines this Mac is a client of (docs/phase-25.md, E385): "Server hinzufügen …" connects a
//! machine over ssh, installs the server there where it has none, and keeps the machine in the app's list without
//! making a workspace; the workspaces panel then lists that server's workspaces under its name. Its workspaces are made
//! there, and a copy on this Mac only once one is first shown (E207).

mod connect;
mod open;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use ide_core::explain::Explained;
use ide_remote::Target;
use ide_server::Client;
use ide_wire::{Call, NewWorkspace, Reply, WorkspaceEntry, WorkspaceList};
use serde::{Deserialize, Serialize};
use splat_i18n::t;

use crate::context::AppContext;
use crate::window::WindowController;

pub(crate) use open::{create_in, open_entry};

/// The servers the user added, kept in the app's state.
const KEPT: ide_core::settings::StateKey<Vec<Kept>> = ide_core::settings::StateKey::new("addedServers", Vec::new);

/// A server the user added, as the app keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    target: Target,
}

/// Where the connection to an added server stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Reach {
    Connecting,
    Connected,
    /// It could not be reached, with what went wrong.
    Failed(String),
    /// It answers, but one of the two sides has to be updated first.
    Mismatch(Mismatch),
}

/// Which side of an added server's connection is too old for the other, briefly for its heading and in a sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Mismatch {
    pub(crate) brief: &'static str,
    pub(crate) why: String,
}

/// Why an added server is not connected.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Lost {
    Away(Explained),
    Mismatch(Mismatch),
}

impl From<Explained> for Lost {
    fn from(why: Explained) -> Lost {
        Lost::Away(why)
    }
}

/// An added server with its connection and the list it gave last.
pub(crate) struct Attached {
    pub(crate) target: Target,
    pub(crate) reach: Reach,
    pub(crate) list: WorkspaceList,
    client: Option<Arc<Client>>,
}

impl Attached {
    /// How the app knows the server, and its heading names it.
    pub(crate) fn key(&self) -> String {
        self.target.account()
    }
}

/// The servers the user added.
#[derive(Default)]
pub(crate) struct Servers {
    attached: RefCell<Vec<Attached>>,
    /// The sheet that picks a new workspace's folder on one of them, while it shows.
    browsing: RefCell<Option<objc2::rc::Retained<ide_ui_workspaces::browse::FolderBrowser>>>,
}

impl Servers {
    /// Each added server's key, heading, reach and workspaces, in the order they were added.
    pub(crate) fn sections(&self) -> Vec<(String, Reach, Vec<WorkspaceEntry>)> {
        (self.attached.borrow().iter())
            .map(|server| (server.key(), server.reach.clone(), server.list.workspaces.clone()))
            .collect()
    }

    pub(crate) fn target(&self, key: &str) -> Option<Target> {
        self.find(key, |server| server.target.clone())
    }

    pub(crate) fn client(&self, key: &str) -> Option<Arc<Client>> {
        self.find(key, |server| server.client.clone()).flatten()
    }

    /// Why waiting for server `key` is in vain, as one of the two sides has to be updated.
    pub(crate) fn mismatch(&self, key: &str) -> Option<String> {
        self.find(key, |server| match &server.reach {
            Reach::Mismatch(mismatch) => Some(mismatch.why.clone()),
            _ => None,
        })
        .flatten()
    }

    pub(crate) fn entry(&self, key: &str, id: &str) -> Option<WorkspaceEntry> {
        self.find(key, |server| {
            (server.list.workspaces.iter()).find(|entry| entry.id == id).cloned()
        })
        .flatten()
    }

    /// Leaves workspace `id` of server `key` out until the server's list says otherwise.
    pub(crate) fn forget(&self, key: &str, id: &str) {
        self.update(key, |server| server.list.workspaces.retain(|entry| entry.id != id));
    }

    fn find<R>(&self, key: &str, read: impl FnOnce(&Attached) -> R) -> Option<R> {
        self.attached
            .borrow()
            .iter()
            .find(|server| server.key() == key)
            .map(read)
    }

    fn update(&self, key: &str, change: impl FnOnce(&mut Attached)) {
        if let Some(server) = self.attached.borrow_mut().iter_mut().find(|server| server.key() == key) {
            change(server);
        }
    }

    fn attach(&self, target: Target) {
        self.attached.borrow_mut().push(Attached {
            target,
            reach: Reach::Connecting,
            list: WorkspaceList::default(),
            client: None,
        });
    }

    fn remove(&self, key: &str) {
        self.attached.borrow_mut().retain(|server| server.key() != key);
    }

    fn kept(&self) -> Vec<Kept> {
        (self.attached.borrow().iter())
            .map(|server| Kept {
                target: server.target.clone(),
            })
            .collect()
    }

    /// Notes the connection to server `key` that was made, or failed with `failure`; whether it was made.
    fn reached(&self, key: &str, client: Result<Arc<Client>, Lost>) -> bool {
        let made = client.is_ok();
        self.update(key, |server| match client {
            Ok(client) => {
                server.reach = Reach::Connected;
                server.client = Some(client);
            }
            Err(lost) => {
                server.reach = match lost {
                    Lost::Away(why) => Reach::Failed(why.0),
                    Lost::Mismatch(mismatch) => Reach::Mismatch(mismatch),
                };
                server.client = None;
            }
        });
        made
    }

    /// Lets go of `client`, server `key`'s that stopped answering, whose end the app then hears of.
    fn let_go(&self, key: &str, client: &Arc<Client>) {
        self.update(key, |server| {
            (server.client).take_if(|known| Arc::ptr_eq(known, client));
        });
    }

    /// The machine of server `key` to connect once more, which now counts as connecting; none while it is connected
    /// or once it is no longer added.
    fn again(&self, key: &str) -> Option<Target> {
        let target = self
            .find(key, |server| {
                (server.reach != Reach::Connected).then(|| server.target.clone())
            })
            .flatten()?;
        self.update(key, |server| server.reach = Reach::Connecting);
        Some(target)
    }
}

fn kept() -> Vec<Kept> {
    ide_core::settings::State::load_user().get(&KEPT)
}

fn keep(cx: &AppContext) {
    let kept = cx.servers().kept();
    if let Err(error) = ide_core::settings::State::load_user().set(&KEPT, &kept) {
        crate::diag::report("keeping the added servers", error);
    }
}

/// Connects the servers the user added, as the app starts.
pub(crate) fn launched(cx: &AppContext) {
    for kept in kept() {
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
    connect::start(cx.back(), key, connection);
    crate::server_workspaces::refresh_panels(cx);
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
    connect::start(cx.back(), key.to_owned(), connection);
}

/// Reads the list of server `key` anew.
pub(crate) fn read(cx: &AppContext, key: &str) {
    let Some(client) = cx.servers().client(key) else { return };
    let (back, key) = (cx.back(), key.to_owned());
    crate::server_link::off_main(move || {
        let list = listed(&client);
        ide_core::main_thread::main_soon(move || {
            back.with(|cx| {
                if let Some(list) = list {
                    cx.servers().update(&key, |server| server.list = list);
                    crate::server_workspaces::refresh_panels(cx);
                }
            });
        });
    });
}

/// The list `client`'s server gives.
fn listed(client: &Client) -> Option<WorkspaceList> {
    match client.call(Call::Workspaces, connect::ASK) {
        Ok(Reply::Workspaces(list)) => Some(list),
        _ => None,
    }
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
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
