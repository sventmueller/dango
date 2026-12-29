//! The Software Factory's place in the hub (docs/phase-22.md, stage 4, E289): the server installs the [`runtime`] as
//! a [`Factory`], the hub hands it the clients' factory calls and carries its events and its questions
//! to the Mac clients. A server without one, as a Linux server without a working sandbox (E303), knows no factory call.
//! The factory itself lives in `ide-server-factory`.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_core::LockIgnoringPoison;
pub use ide_server_factory::*;
use ide_wire::capability::ORDERS;
use ide_wire::{Content, Refusal, refusal};

/// How long one Mac client may take to answer the factory's question, and the factory the server's.
pub(crate) const WAIT: Duration = Duration::from_secs(2);

/// How long the iPhone's bridge waits for the factory's answer about orders.
const ORDERS_WAIT: Duration = Duration::from_secs(10);

/// The factory the server installed, if any, why it has none where it cannot run one, and whether one still starts.
#[derive(Default)]
pub(crate) struct Slot {
    installed: Mutex<Option<Arc<dyn Factory>>>,
    off: Mutex<Option<&'static str>>,
    starting: AtomicBool,
}

impl Slot {
    pub(crate) fn set(&self, factory: Arc<dyn Factory>) {
        *self.installed.lock_ignoring_poison() = Some(factory);
    }

    /// Says that a factory starts, so a client that connects before it runs hears that the server has one.
    pub(crate) fn starts(&self) {
        self.starting.store(true, Ordering::Relaxed);
    }

    /// Runs no factory, for `why`, which the iPhone hears when it starts an order.
    pub(crate) fn off(&self, why: &'static str) {
        *self.off.lock_ignoring_poison() = Some(why);
    }

    fn get(&self) -> Option<Arc<dyn Factory>> {
        self.installed.lock_ignoring_poison().clone()
    }

    /// Whether the server app installed a factory, which a server under Linux never does.
    pub(crate) fn is_installed(&self) -> bool {
        self.get().is_some()
    }

    /// Whether the server has a factory or one that still starts.
    pub(crate) fn may_run(&self) -> bool {
        self.is_installed() || self.starting.load(Ordering::Relaxed) && self.off_why().is_none()
    }

    /// Why the server runs no factory, where it said so.
    pub(crate) fn off_why(&self) -> Option<&'static str> {
        *self.off.lock_ignoring_poison()
    }

    /// The running orders of `root`, by name; none without a factory, and `None` when it did not answer in time.
    pub(crate) fn running_in(&self, root: &Path) -> Option<Vec<String>> {
        let Some(factory) = self.get() else {
            return Some(Vec::new());
        };
        let (tell, heard) = mpsc::channel();
        factory.running_in(
            root.to_path_buf(),
            Box::new(move |orders| {
                let _ = tell.send(orders);
            }),
        );
        heard.recv_timeout(WAIT).ok()
    }

    /// Reads `call` as one to the factory, or says why it is none; without a factory no such call is known.
    pub(crate) fn read(&self, call: &Content) -> Result<ide_leitstand::wire::Call, Refusal> {
        if self.is_installed() {
            crate::calls::read_addon(ORDERS, call)
        } else if self.may_run() {
            Err(Refusal::coded(
                refusal::BUSY,
                "the factory still starts; the call did not run",
            ))
        } else {
            Err(crate::calls::no_addon(ORDERS))
        }
    }

    /// Hands `call` to the factory; without one `answer` hears `None` at once.
    pub(crate) fn call(&self, call: ide_leitstand::wire::Call, answer: Answer) {
        match self.get() {
            Some(factory) => factory.call(call, answer),
            None => answer(None),
        }
    }

    /// The factory's answer to `call`, read as `T`; none without a factory, one that does not answer within `wait` or
    /// one that answers something else. Blocks, so never on the main thread.
    pub(crate) fn ask<T: serde::de::DeserializeOwned>(
        &self,
        call: ide_leitstand::wire::Call,
        wait: Duration,
    ) -> Option<T> {
        let (tell, heard) = mpsc::channel();
        self.call(
            call,
            Box::new(move |answer| {
                let _ = tell.send(answer);
            }),
        );
        let answer = heard.recv_timeout(wait).ok()??;
        (answer.read())
            .inspect_err(|why| ide_core::diag::report("reading the factory's answer", why))
            .ok()
    }

    /// Hands the factory what client `client` asks of its session `id`; without one `answer` hears `None` at once.
    pub(crate) fn session(&self, client: u64, id: u64, call: OnSession, answer: Answer) {
        match self.get() {
            Some(factory) => factory.session(client, id, call, answer),
            None => answer(None),
        }
    }

    /// The factory's answer to the iPhone's `call` about the orders of `root`; `None` without a factory or while it does
    /// not run for the folder. Blocks, so never on the main thread.
    pub(crate) fn orders(&self, root: &Path, call: OrderCall) -> Option<OrderAnswer> {
        let factory = self.get()?;
        let (tell, heard) = mpsc::channel();
        factory.orders(
            root.to_path_buf(),
            call,
            Box::new(move |answer| {
                let _ = tell.send(answer);
            }),
        );
        match heard.recv_timeout(ORDERS_WAIT) {
            Ok(answer) => answer,
            Err(mpsc::RecvTimeoutError::Timeout) => Some(OrderAnswer::Late),
            Err(mpsc::RecvTimeoutError::Disconnected) => None,
        }
    }

    /// Asks the factory for every running order, by name; `None` without a factory.
    pub(crate) fn ask_running(&self) -> Option<mpsc::Receiver<Vec<String>>> {
        let factory = self.get()?;
        let (tell, heard) = mpsc::channel();
        factory.running(Box::new(move |orders| {
            let _ = tell.send(orders);
        }));
        Some(heard)
    }

    /// As [`Slot::ask_running`], with the orders whose Codex session waits for its next prompt.
    pub(crate) fn ask_running_or_open(&self) -> Option<mpsc::Receiver<Vec<String>>> {
        let factory = self.get()?;
        let (tell, heard) = mpsc::channel();
        factory.running_or_open(Box::new(move |orders| {
            let _ = tell.send(orders);
        }));
        Some(heard)
    }

    pub(crate) fn client_left(&self, client: u64) {
        if let Some(factory) = self.get() {
            factory.client_left(client);
        }
    }
}

/// What the factory asked by [`Slot::ask_running`] said; `None` when it did not answer by `until`.
pub(crate) fn orders_until(heard: &mpsc::Receiver<Vec<String>>, until: Instant) -> Option<Vec<String>> {
    let left = until.saturating_duration_since(Instant::now());
    heard.recv_timeout(left.min(WAIT)).ok()
}
