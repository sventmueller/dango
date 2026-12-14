//! The Software Factory's place in the hub (docs/phase-22.md, stage 4, E289): the server installs the [`runtime`] as
//! a [`Factory`], the hub hands it the clients' factory calls as JSON text and carries its events and its questions
//! to the Mac clients. A server without one, as a Linux server without a working sandbox (E303), answers every factory
//! call with nothing.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_companion::{Detail, OrderAct, Session};
use ide_core::LockIgnoringPoison;
use ide_wire::Event;

use crate::hub::Hub;

pub mod here;
pub mod host_services;
pub mod order_core;
pub mod runtime;

/// How long one Mac client may take to answer the factory's question.
const WAIT: Duration = Duration::from_secs(2);

/// How long the iPhone's bridge waits for the factory's answer about orders.
const ORDERS_WAIT: Duration = Duration::from_secs(10);

/// What the iPhone asks of the orders of one folder (E254), in its own ids: an order's session id is
/// `<workspace>-order-<order>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrderCall {
    /// The folder's orders as sessions of workspace `workspace`; answers [`OrderAnswer::Sessions`].
    Sessions { workspace: String },
    /// Order `session` of workspace `workspace` as the iPhone shows it; answers [`OrderAnswer::Detail`].
    View { workspace: String, session: String },
    /// The diff of file `file` of order `session`; answers [`OrderAnswer::Detail`].
    Diff {
        workspace: String,
        session: String,
        file: String,
    },
    /// Does `act` with order `session`; answers [`OrderAnswer::Done`].
    Act {
        workspace: String,
        session: String,
        act: OrderAct,
    },
    /// Starts an order from `text`, its first line the title; answers [`OrderAnswer::Done`].
    New(String),
}

/// The factory's answer to an [`OrderCall`].
#[derive(Debug, Clone, PartialEq)]
pub enum OrderAnswer {
    Sessions(Vec<Session>),
    Detail(Box<Detail>),
    Done,
    /// Not carried out, with why in one sentence.
    Refused(String),
}

/// The Software Factory as the hub reaches it, from the connections' threads.
pub trait Factory: Send + Sync {
    /// Answers the factory call `call` of client `client` by calling `answer` once, `None` when it has no answer.
    fn call(&self, client: u64, call: String, answer: Box<dyn FnOnce(Option<String>) + Send>);
    /// Client `client` went away; what it followed goes, its orders run on.
    fn client_left(&self, client: u64);
    /// Answers the iPhone's `call` about the orders of the trusted folder `root` by calling `answer` once, `None`
    /// while the factory does not run for that folder.
    fn orders(&self, root: PathBuf, call: OrderCall, answer: Box<dyn FnOnce(Option<OrderAnswer>) + Send>) {
        let _ = (root, call);
        answer(None);
    }
    /// Calls `answer` once with the names of the running orders, which a restart would stop.
    fn running(&self, answer: Box<dyn FnOnce(Vec<String>) + Send>) {
        answer(Vec::new());
    }
}

/// The factory the server installed, if any, and why it has none where it cannot run one.
#[derive(Default)]
pub(crate) struct Slot(Mutex<Option<Arc<dyn Factory>>>, Mutex<Option<&'static str>>);

impl Slot {
    fn get(&self) -> Option<Arc<dyn Factory>> {
        self.0.lock_ignoring_poison().clone()
    }
}

impl Hub {
    /// Runs `factory` for the clients' factory calls from now on.
    pub fn set_factory(&self, factory: Arc<dyn Factory>) {
        *self.factory_slot().0.lock_ignoring_poison() = Some(factory);
    }

    /// Runs no factory, for `why`, which the iPhone hears when it starts an order.
    pub fn factory_off(&self, why: &'static str) {
        *self.factory_slot().1.lock_ignoring_poison() = Some(why);
    }

    /// Why the server runs no factory, where it said so.
    pub(crate) fn factory_off_why(&self) -> Option<&'static str> {
        *self.factory_slot().1.lock_ignoring_poison()
    }

    /// Tells every client the factory's event, JSON text.
    pub fn factory_event(&self, event: String) {
        self.broadcast(&Event::Factory(event));
    }

    /// Whether a Mac client finished its handshake, which then posts the factory's notifications itself.
    pub fn has_mac_client(&self) -> bool {
        !self.mac_clients().is_empty()
    }

    /// Asks the Mac clients the factory's question `ask`, JSON text, the newest first, until one answers; `None` when
    /// none did in time. Blocks for up to two seconds per client, so never on a thread a client's answer needs.
    pub fn ask_factory(&self, ask: &str) -> Option<String> {
        for connection in self.mac_clients() {
            let (tell, heard) = mpsc::channel();
            connection.ask_factory(
                ask.to_string(),
                WAIT,
                Box::new(move |answer| {
                    let _ = tell.send(answer);
                }),
            );
            if let Ok(Some(answer)) = heard.recv() {
                return Some(answer);
            }
        }
        None
    }

    /// Hands the factory call `call` of client `client` to the factory; without one `answer` hears `None` at once.
    pub(crate) fn factory_call(&self, client: u64, call: String, answer: Box<dyn FnOnce(Option<String>) + Send>) {
        match self.factory_slot().get() {
            Some(factory) => factory.call(client, call, answer),
            None => answer(None),
        }
    }

    /// Whether the server app installed a factory, which a server under Linux never does.
    pub(crate) fn has_factory(&self) -> bool {
        self.factory_slot().get().is_some()
    }

    /// The factory's answer to the iPhone's `call` about the orders of `root`; `None` without a factory, while it
    /// does not run for the folder, or when it did not answer in time. Blocks, so never on the main thread.
    pub(crate) fn orders(&self, root: &Path, call: OrderCall) -> Option<OrderAnswer> {
        let factory = self.factory_slot().get()?;
        let (tell, heard) = mpsc::channel();
        factory.orders(
            root.to_path_buf(),
            call,
            Box::new(move |answer| {
                let _ = tell.send(answer);
            }),
        );
        heard.recv_timeout(ORDERS_WAIT).ok().flatten()
    }

    /// Trusts on this machine the remote workspaces of `held` a Mac let run programs here (E209), relative folders
    /// below `home`, and starts their orders; only off the Mac, where no app writes the trust file (E294).
    pub(crate) fn trust_held(&self, held: &[ide_wire::HeldWorkspace], home: &Path) {
        if cfg!(target_vendor = "apple") {
            return;
        }
        let trust = ide_project::TrustStore::open();
        for folder in held.iter().filter(|one| one.trusted).map(|one| home.join(&one.folder)) {
            if let Err(why) = trust.trust(&folder) {
                ide_core::diag::report("trusting a remote workspace", why);
                continue;
            }
            if let Ok(call) = serde_json::to_string(&ide_leitstand::wire::Call::Attach(folder)) {
                self.factory_call(0, call, Box::new(|_| {}));
            }
        }
    }

    /// What a restart would end: the busy agents, the agents in front in terminals and the running orders. Blocks for
    /// up to two seconds while the factory answers, so never on the main thread.
    pub fn everything_running(&self) -> Vec<String> {
        let mut running = self.running_work();
        let Some(factory) = self.factory_slot().get() else {
            return running;
        };
        let (tell, heard) = mpsc::channel();
        factory.running(Box::new(move |orders| {
            let _ = tell.send(orders);
        }));
        for order in heard.recv_timeout(WAIT).unwrap_or_default() {
            if !running.contains(&order) {
                running.push(order);
            }
        }
        running
    }

    /// Client `client` went away.
    pub(crate) fn factory_client_left(&self, client: u64) {
        if let Some(factory) = self.factory_slot().get() {
            factory.client_left(client);
        }
    }
}

#[cfg(test)]
mod tests;
