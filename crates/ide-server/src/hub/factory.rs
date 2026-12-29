//! The Software Factory the server app installs, reached through the hub.

use std::sync::Arc;

use ide_server_factory::Factory;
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

#[cfg(test)]
mod tests;
