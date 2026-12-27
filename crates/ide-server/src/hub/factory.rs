//! The Software Factory the server app installs, reached through the hub, and what the factory reaches of the server.

use std::path::PathBuf;
use std::sync::Arc;

use ide_server_factory::{Factory, Host};
use ide_session::accounts::{Chosen, Harness};
use ide_wire::Content;
use ide_wire::capability::ORDERS;

use super::Hub;
use crate::factory::WAIT;

impl Hub {
    pub fn set_factory(&self, factory: Arc<dyn Factory>) {
        self.factory.set(factory);
    }

    /// Runs no factory, for `why`, which the iPhone hears when it starts an order.
    pub fn factory_off(&self, why: &'static str) {
        self.factory.off(why);
    }

    /// Tells every client that shows orders the factory's event.
    pub fn factory_event(&self, event: &ide_leitstand::wire::Event) {
        self.clients.tell(ORDERS, event);
    }

    /// Whether a Mac client finished its handshake, which then posts the factory's notifications itself.
    pub fn has_mac_client(&self) -> bool {
        !self.clients.with_windows().is_empty()
    }

    /// Asks the Mac clients the factory's question `ask`, the newest first, until one answers; `None` when none did in
    /// time. Blocks for up to two seconds per client, so never on a thread a client's answer needs.
    pub fn ask_factory(&self, ask: &ide_leitstand::wire::Ask) -> Option<Content> {
        let question = Content::of(ask)
            .inspect_err(|error| ide_core::diag::report("writing a question of the factory", error))
            .ok()?;
        self.clients.ask_windows(ORDERS, &question, WAIT)
    }
}

impl Host for Hub {
    fn set_factory(&self, factory: Arc<dyn Factory>) {
        Hub::set_factory(self, factory);
    }

    fn factory_starts(&self) {
        self.factory.starts();
    }

    fn factory_off(&self, why: &'static str) {
        Hub::factory_off(self, why);
    }

    fn factory_event(&self, event: &ide_leitstand::wire::Event) {
        Hub::factory_event(self, event);
    }

    fn broadcast(&self, event: &ide_wire::Event) {
        self.clients.broadcast(event);
    }

    fn has_mac_client(&self) -> bool {
        Hub::has_mac_client(self)
    }

    fn order_folders(&self) -> Vec<PathBuf> {
        Hub::order_folders(self)
    }

    fn wake_companion(&self) {
        self.companion.changed();
    }

    fn login_environment(&self) -> Vec<(String, String)> {
        self.agents().login_environment().to_vec()
    }

    fn ci_host_rules(&self) -> Vec<ide_ci::HostRule> {
        self.ci_hosts.rules()
    }

    fn unsaved_tokens(&self) -> ide_ci::Unsaved {
        self.companion.unsaved_tokens().clone()
    }

    fn post_notice(&self, notice: &ide_agent_host::notify::Notice) {
        self.agents().post_notice(notice);
    }

    fn agent_account(&self, harness: Harness) -> Option<Chosen> {
        self.accounts().chosen(harness)
    }

    fn limit_reached(&self, limit: &ide_leitstand::wire::AccountLimit) -> Option<String> {
        self.accounts().order_limit_reached(limit)
    }
}

#[cfg(test)]
mod tests;
