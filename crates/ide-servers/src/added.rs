//! The servers on other machines the user added: where each connection stands, the workspaces each listed last, and
//! what the app keeps of them.

use std::cell::RefCell;
use std::sync::Arc;

use ide_core::explain::Explained;
use ide_core::settings::State;
use ide_remote::Target;
use ide_server_client::Client;
use ide_wire::{WorkspaceEntry, WorkspaceList};
use serde::{Deserialize, Serialize};

const KEPT: ide_core::settings::StateKey<Vec<Kept>> = ide_core::settings::StateKey::new("addedServers", Vec::new);

/// A server the user added, as the app keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub target: Target,
    /// The id by which other servers know it, once it told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
}

/// Where the connection to an added server stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reach {
    Connecting,
    Connected,
    Failed(String),
    /// It answers, but one of the two sides has to be updated first.
    Mismatch(Mismatch),
}

/// Which side of an added server's connection is too old for the other, briefly for its heading and in a sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mismatch {
    pub brief: &'static str,
    pub why: String,
}

/// Why an added server is not connected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lost {
    Away(Explained),
    Mismatch(Mismatch),
}

impl From<Explained> for Lost {
    fn from(why: Explained) -> Lost {
        Lost::Away(why)
    }
}

/// An added server with its connection and the list it gave last.
struct Attached {
    target: Target,
    /// As [`Kept::server`].
    server: Option<String>,
    reach: Reach,
    list: WorkspaceList,
    client: Option<Arc<Client>>,
}

impl Attached {
    /// How the app knows the server, and its heading names it.
    fn key(&self) -> String {
        self.target.account()
    }
}

#[derive(Default)]
pub struct Servers {
    attached: RefCell<Vec<Attached>>,
}

impl Servers {
    /// Each added server's key, heading, reach and workspaces, in the order they were added.
    pub fn sections(&self) -> Vec<(String, Reach, Vec<WorkspaceEntry>)> {
        (self.attached.borrow().iter())
            .map(|server| (server.key(), server.reach.clone(), server.list.workspaces.clone()))
            .collect()
    }

    pub fn target(&self, key: &str) -> Option<Target> {
        self.find(key, |server| server.target.clone())
    }

    pub fn client(&self, key: &str) -> Option<Arc<Client>> {
        self.find(key, |server| server.client.clone()).flatten()
    }

    /// Why waiting for server `key` is in vain, as one of the two sides has to be updated.
    pub fn mismatch(&self, key: &str) -> Option<String> {
        self.find(key, |server| match &server.reach {
            Reach::Mismatch(mismatch) => Some(mismatch.why.clone()),
            _ => None,
        })
        .flatten()
    }

    pub fn entry(&self, key: &str, id: &str) -> Option<WorkspaceEntry> {
        self.find(key, |server| {
            (server.list.workspaces.iter()).find(|entry| entry.id == id).cloned()
        })
        .flatten()
    }

    /// Leaves workspace `id` of server `key` out until the server's list says otherwise.
    pub fn forget(&self, key: &str, id: &str) {
        self.update(key, |server| server.list.workspaces.retain(|entry| entry.id != id));
    }

    fn find<R>(&self, key: &str, read: impl FnOnce(&Attached) -> R) -> Option<R> {
        self.attached
            .borrow()
            .iter()
            .find(|server| server.key() == key)
            .map(read)
    }

    pub fn took(&self, key: &str, list: WorkspaceList) {
        self.update(key, |server| server.list = list);
    }

    fn update(&self, key: &str, change: impl FnOnce(&mut Attached)) {
        if let Some(server) = self.attached.borrow_mut().iter_mut().find(|server| server.key() == key) {
            change(server);
        }
    }

    /// Notes the id by which other servers know server `key`; whether that is new.
    pub fn know(&self, key: &str, id: &str) -> bool {
        let is_new = self.find(key, |server| server.server.as_deref() != Some(id));
        self.update(key, |server| server.server = Some(id.to_owned()));
        is_new.unwrap_or_default()
    }

    /// The key of the server that others know by `id`.
    pub fn known_as(&self, id: &str) -> Option<String> {
        let attached = self.attached.borrow();
        let known = attached.iter().find(|server| server.server.as_deref() == Some(id));
        known.map(Attached::key)
    }

    /// Whether `client` gave way to another connection to server `key`.
    pub fn is_replaced(&self, key: &str, client: &std::sync::Weak<Client>) -> bool {
        let now = self.client(key);
        now.is_some_and(|now| !std::ptr::eq(Arc::as_ptr(&now), client.as_ptr()))
    }

    pub fn attach(&self, kept: Kept) {
        self.attached.borrow_mut().push(Attached {
            target: kept.target,
            server: kept.server,
            reach: Reach::Connecting,
            list: WorkspaceList::default(),
            client: None,
        });
    }

    pub fn remove(&self, key: &str) {
        self.attached.borrow_mut().retain(|server| server.key() != key);
    }

    pub fn kept(&self) -> Vec<Kept> {
        (self.attached.borrow().iter())
            .map(|server| Kept {
                target: server.target.clone(),
                server: server.server.clone(),
            })
            .collect()
    }

    /// Notes the connection to server `key` that was made, or failed with `failure`; whether it was made.
    pub fn reached(&self, key: &str, client: Result<Arc<Client>, Lost>) -> bool {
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
    pub fn let_go(&self, key: &str, client: &Arc<Client>) {
        self.update(key, |server| {
            (server.client).take_if(|known| Arc::ptr_eq(known, client));
        });
    }

    /// The machine of server `key` to connect once more, which now counts as connecting; none while it is connected
    /// or once it is no longer added.
    pub fn again(&self, key: &str) -> Option<Target> {
        let target = self
            .find(key, |server| {
                (server.reach != Reach::Connected).then(|| server.target.clone())
            })
            .flatten()?;
        self.update(key, |server| server.reach = Reach::Connecting);
        Some(target)
    }
}

/// The servers the last run kept.
pub fn stored() -> Vec<Kept> {
    State::load_user().get(&KEPT)
}

/// Keeps `servers` for the next run.
pub fn store(servers: &Servers) -> std::io::Result<()> {
    State::load_user().set(&KEPT, &servers.kept())
}

#[cfg(test)]
mod tests;
