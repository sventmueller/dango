//! A hub that keeps what the factory tells it, for the tests of the factory without a server.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ide_agent_host::notify::Notice;
use ide_core::LockIgnoringPoison;

use crate::{Factory, Host};

#[derive(Default)]
pub(crate) struct Hub {
    pub(crate) mac: AtomicBool,
    pub(crate) env: Vec<(String, String)>,
    pub(crate) rules: Vec<ide_ci::HostRule>,
    pub(crate) installed: Mutex<Option<Arc<dyn Factory>>>,
    pub(crate) off: Mutex<Option<&'static str>>,
    pub(crate) events: Mutex<Vec<ide_leitstand::wire::Event>>,
    pub(crate) told: Mutex<Vec<ide_wire::Event>>,
    pub(crate) notices: Arc<Mutex<Vec<Notice>>>,
}

impl Hub {
    /// A hub with a Mac client when `mac`.
    pub(crate) fn with_mac(mac: bool) -> Arc<Hub> {
        let hub = Hub::default();
        hub.mac.store(mac, Ordering::Relaxed);
        Arc::new(hub)
    }
}

impl Host for Hub {
    fn set_factory(&self, factory: Arc<dyn Factory>) {
        *self.installed.lock_ignoring_poison() = Some(factory);
    }

    fn factory_starts(&self) {}

    fn factory_off(&self, why: &'static str) {
        *self.off.lock_ignoring_poison() = Some(why);
    }

    fn factory_event(&self, event: &ide_leitstand::wire::Event) {
        self.events.lock_ignoring_poison().push(event.clone());
    }

    fn broadcast(&self, event: &ide_wire::Event) {
        self.told.lock_ignoring_poison().push(event.clone());
    }

    fn has_mac_client(&self) -> bool {
        self.mac.load(Ordering::Relaxed)
    }

    fn order_folders(&self) -> Vec<PathBuf> {
        Vec::new()
    }

    fn wake_companion(&self) {}

    fn login_environment(&self) -> Vec<(String, String)> {
        self.env.clone()
    }

    fn ci_host_rules(&self) -> Vec<ide_ci::HostRule> {
        self.rules.clone()
    }

    fn unsaved_tokens(&self) -> ide_ci::Unsaved {
        ide_ci::Unsaved::default()
    }

    fn post_notice(&self, notice: &Notice) {
        self.notices.lock_ignoring_poison().push(notice.clone());
    }
}
