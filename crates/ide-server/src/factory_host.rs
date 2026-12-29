//! What the Software Factory reaches of the server.

use std::path::PathBuf;
use std::sync::Arc;

use ide_core::explain::Explained;
use ide_leitstand::LimitedOrder;
use ide_server_factory::{Factory, Host};
use ide_session::accounts::{Chosen, Harness};
use ide_session::turns::Turns;

use crate::hub::Hub;

impl Host for Hub {
    fn set_factory(&self, factory: Arc<dyn Factory>) {
        Hub::set_factory(self, factory);
    }

    fn factory_starts(&self) {
        self.factory().starts();
    }

    fn factory_off(&self, why: &'static str) {
        Hub::factory_off(self, why);
    }

    fn factory_event(&self, event: &ide_leitstand::wire::Event) {
        Hub::factory_event(self, event);
    }

    fn broadcast(&self, event: &ide_wire::Event) {
        self.connected().broadcast(event);
    }

    fn has_mac_client(&self) -> bool {
        Hub::has_mac_client(self)
    }

    fn order_folders(&self) -> Vec<PathBuf> {
        Hub::order_folders(self)
    }

    fn wake_companion(&self) {
        self.companion().changed();
    }

    fn login_environment(&self) -> Vec<(String, String)> {
        self.agents().login_environment().to_vec()
    }

    fn ci_host_rules(&self) -> Vec<ide_ci::HostRule> {
        self.ci_hosts().rules()
    }

    fn unsaved_tokens(&self) -> ide_ci::Unsaved {
        self.companion().unsaved_tokens().clone()
    }

    fn post_notice(&self, notice: &ide_agent_host::notify::Notice) {
        self.agents().post_notice(notice);
    }

    fn agent_account(&self, harness: Harness) -> Option<Chosen> {
        self.accounts().chosen(harness)
    }

    fn keeps_codex_out(&self) -> bool {
        !crate::connectors::lets_in(self)
    }

    fn limited_turns(self: Arc<Self>, order: LimitedOrder) -> Result<Arc<dyn Turns>, Explained> {
        crate::limited::order::turns(&Arc::downgrade(&self), order)
    }

    fn limit_reached(&self, limit: &ide_leitstand::wire::AccountLimit) -> Option<String> {
        self.accounts().order_limit_reached(limit)
    }
}
