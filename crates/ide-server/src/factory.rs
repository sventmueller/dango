//! The Software Factory's place in the hub (docs/phase-22.md, stage 4, E289): the server installs the [`runtime`] as
//! a [`Factory`], the hub hands it the clients' factory calls and carries its events and its questions
//! to the Mac clients. A server without one, as a Linux server without a working sandbox (E303), knows no factory call.
//! The factory itself lives in `ide-server-factory`.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_core::LockIgnoringPoison;
pub use ide_server_factory::*;
use ide_wire::capability::ORDERS;
use ide_wire::{Content, Refusal, refusal};

use crate::hub::Hub;

/// How long one Mac client may take to answer the factory's question.
const WAIT: Duration = Duration::from_secs(2);

/// How long the iPhone's bridge waits for the factory's answer about orders.
const ORDERS_WAIT: Duration = Duration::from_secs(10);

/// The factory the server installed, if any, why it has none where it cannot run one, and whether one still starts.
#[derive(Default)]
pub(crate) struct Slot(
    Mutex<Option<Arc<dyn Factory>>>,
    Mutex<Option<&'static str>>,
    std::sync::atomic::AtomicBool,
);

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

    /// Says that a factory starts, so a client that connects before it runs hears that the server has one.
    pub(crate) fn factory_starts(&self) {
        self.factory_slot().2.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Whether the server has a factory or one that still starts.
    pub(crate) fn may_have_factory(&self) -> bool {
        let starts = self.factory_slot().2.load(std::sync::atomic::Ordering::Relaxed);
        self.has_factory() || starts && self.factory_off_why().is_none()
    }

    /// Runs no factory, for `why`, which the iPhone hears when it starts an order.
    pub fn factory_off(&self, why: &'static str) {
        *self.factory_slot().1.lock_ignoring_poison() = Some(why);
    }

    /// Why the server runs no factory, where it said so.
    pub(crate) fn factory_off_why(&self) -> Option<&'static str> {
        *self.factory_slot().1.lock_ignoring_poison()
    }

    /// Tells every client that shows orders the factory's event.
    pub fn factory_event(&self, event: &ide_leitstand::wire::Event) {
        self.tell(ORDERS, event);
    }

    /// Whether a Mac client finished its handshake, which then posts the factory's notifications itself.
    pub fn has_mac_client(&self) -> bool {
        !self.window_clients().is_empty()
    }

    /// Asks the Mac clients the factory's question `ask`, the newest first, until one answers; `None` when none did in
    /// time. Blocks for up to two seconds per client, so never on a thread a client's answer needs.
    pub fn ask_factory(&self, ask: &ide_leitstand::wire::Ask) -> Option<Content> {
        self.ask_windows(ORDERS, &Content::of(ask).ok()?, WAIT)
    }

    /// The running orders of `root`, by name; none without a factory, and `None` when it did not answer in time.
    pub(crate) fn orders_running_in(&self, root: &Path) -> Option<Vec<String>> {
        let Some(factory) = self.factory_slot().get() else {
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
    pub(crate) fn read_factory_call(&self, call: &Content) -> Result<ide_leitstand::wire::Call, Refusal> {
        if self.has_factory() {
            crate::bridge::read_addon(ORDERS, call)
        } else if self.may_have_factory() {
            Err(Refusal::coded(
                refusal::BUSY,
                "the factory still starts; the call did not run",
            ))
        } else {
            Err(Refusal::coded(
                refusal::UNKNOWN,
                format!("the server has no `{ORDERS}`"),
            ))
        }
    }

    /// Hands `call` to the factory; without one `answer` hears `None` at once.
    pub(crate) fn factory_call(&self, call: ide_leitstand::wire::Call, answer: Answer) {
        match self.factory_slot().get() {
            Some(factory) => factory.call(call, answer),
            None => answer(None),
        }
    }

    /// Hands the factory what client `client` asks of its session `id`; without one `answer` hears `None` at once.
    pub(crate) fn factory_session(&self, client: u64, id: u64, call: OnSession, answer: Answer) {
        match self.factory_slot().get() {
            Some(factory) => factory.session(client, id, call, answer),
            None => answer(None),
        }
    }

    /// Whether the server app installed a factory, which a server under Linux never does.
    pub(crate) fn has_factory(&self) -> bool {
        self.factory_slot().get().is_some()
    }

    /// The factory's answer to the iPhone's `call` about the orders of `root`; `None` without a factory or while it does
    /// not run for the folder. Blocks, so never on the main thread.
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
        match heard.recv_timeout(ORDERS_WAIT) {
            Ok(answer) => answer,
            Err(mpsc::RecvTimeoutError::Timeout) => Some(OrderAnswer::Late),
            Err(mpsc::RecvTimeoutError::Disconnected) => None,
        }
    }

    /// Asks the factory for every running order, by name; `None` without a factory.
    pub(crate) fn ask_running_orders(&self) -> Option<mpsc::Receiver<Vec<String>>> {
        let factory = self.factory_slot().get()?;
        let (tell, heard) = mpsc::channel();
        factory.running(Box::new(move |orders| {
            let _ = tell.send(orders);
        }));
        Some(heard)
    }

    /// Client `client` went away.
    pub(crate) fn factory_client_left(&self, client: u64) {
        if let Some(factory) = self.factory_slot().get() {
            factory.client_left(client);
        }
    }
}

impl Host for Hub {
    fn set_factory(&self, factory: Arc<dyn Factory>) {
        Hub::set_factory(self, factory);
    }

    fn factory_starts(&self) {
        Hub::factory_starts(self);
    }

    fn factory_off(&self, why: &'static str) {
        Hub::factory_off(self, why);
    }

    fn factory_event(&self, event: &ide_leitstand::wire::Event) {
        Hub::factory_event(self, event);
    }

    fn broadcast(&self, event: &ide_wire::Event) {
        Hub::broadcast(self, event);
    }

    fn has_mac_client(&self) -> bool {
        Hub::has_mac_client(self)
    }

    fn order_folders(&self) -> Vec<PathBuf> {
        Hub::order_folders(self)
    }

    fn wake_companion(&self) {
        crate::bridge::wake(self);
    }

    fn login_environment(&self) -> Vec<(String, String)> {
        self.agents().login_environment()
    }

    fn ci_host_rules(&self) -> Vec<ide_ci::HostRule> {
        self.ci_hosts().rules()
    }

    fn post_notice(&self, notice: &ide_agent_host::notify::Notice) {
        self.agents().post_notice(notice);
    }
}

/// What the factory asked by [`Hub::ask_running_orders`] said; `None` when it did not answer by `until`.
pub(crate) fn orders_until(heard: &mpsc::Receiver<Vec<String>>, until: Instant) -> Option<Vec<String>> {
    let left = until.saturating_duration_since(Instant::now());
    heard.recv_timeout(left.min(WAIT)).ok()
}

#[cfg(test)]
mod tests;
