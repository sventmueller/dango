//! What tests of the sessions and of the app that holds them share: a served hub and a host without an app.

use std::cell::{Cell, OnceCell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use ide_agent_host::reach::{Rested, Sleeper};
use ide_core::explain::Explained;
use ide_core::testing::Scratch;
use ide_secrets::SecretStore;
use ide_server_client::Client;
use ide_session::SessionId;
use ide_wire::TabEntry;

pub use crate::remote::connected_in_test;
use crate::tabs::{Local, TabStart};
use crate::{AgentTabs, Agents, Back, Greeting, Host, ListedTabs, Return, Settled, Way};

/// A served hub without sessions and a client of it; the folder must outlive both.
#[expect(
    clippy::unwrap_used,
    reason = "only tests serve this hub, which fail where it cannot be served"
)]
pub fn served(name: &str) -> (Scratch, Arc<ide_server::Hub>, Arc<Client>) {
    let dir = Scratch::new(name);
    let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let hub = ide_server::Hub::new("9.9.9", |_| {});
    ide_server::serve(endpoint.listen().unwrap(), Arc::clone(&hub)).unwrap();
    let client = Client::connect(&endpoint, ide_wire::ClientKind::Mac, "1").unwrap();
    (dir, hub, Arc::new(client))
}

/// A way back that leads to no host, so the answers of work that carries it go nowhere.
pub fn nowhere() -> Back {
    struct Nowhere;
    impl Return for Nowhere {
        fn with(&self, _f: &mut dyn FnMut(&dyn Host)) {}
    }
    Back::new(Nowhere)
}

/// A host without windows or a server of its own, whose way back leads nowhere; it notes what it was told.
#[derive(Default)]
pub struct TestHost {
    agents: Rc<Agents>,
    store: OnceCell<Arc<dyn SecretStore>>,
    told: RefCell<Vec<String>>,
    /// Whether a window follows the tabs of every machine.
    pub follows: Cell<bool>,
}

impl TestHost {
    /// What the sessions told this host since the last time, in order.
    pub fn take_told(&self) -> Vec<String> {
        self.told.take()
    }

    fn tell(&self, what: &str, of: impl std::fmt::Display) {
        self.told.borrow_mut().push(format!("{what} {of}"));
    }
}

impl Host for TestHost {
    fn server_agents(&self) -> &Rc<Agents> {
        &self.agents
    }

    fn back(&self) -> Back {
        nowhere()
    }

    fn client(&self) -> Option<Arc<Client>> {
        None
    }

    fn outdated(&self) -> Option<Explained> {
        None
    }

    fn is_quitting(&self) -> bool {
        false
    }

    fn when_settled(&self, then: Settled) {
        then(self);
    }

    fn look_for_server(&self) {
        self.tell("look", "now");
    }

    fn look_for_server_after_pause(&self) {
        self.tell("look", "after a pause");
    }

    fn server_needed(&self) {
        self.tell("needed", "server");
    }

    fn connections(&self) -> Arc<dyn SecretStore> {
        Arc::clone(self.store.get_or_init(|| Arc::new(ide_secrets::Memory::default())))
    }

    fn server_installed(&self, _folder: &Path) -> bool {
        false
    }

    fn factory_way(&self, _session: SessionId) -> Option<(Arc<dyn Way>, u64)> {
        None
    }

    fn greeting(&self) -> Greeting {
        |_| {}
    }
}

impl AgentTabs for TestHost {
    fn session_fed(&self, session: SessionId) {
        self.tell("fed", session.get());
    }

    fn session_link_changed(&self, session: SessionId) {
        self.tell("link", session.get());
    }

    fn session_changed(&self, session: SessionId) {
        self.tell("changed", session.get());
    }

    fn session_resynced(&self, session: SessionId) {
        self.tell("resynced", session.get());
    }

    fn session_shown(&self, _session: SessionId) -> bool {
        false
    }

    fn session_needed(&self, _session: SessionId) -> bool {
        false
    }

    fn session_rests(&self, session: SessionId, _sleeper: &Sleeper) {
        self.tell("rests", session.get());
    }

    fn session_rested(&self, sleeper: &Sleeper, _now: &Rested) {
        self.tell("rested", &sleeper.resume);
    }

    fn retry_unclear(&self) {
        self.tell("retry", "unclear");
    }
}

impl ListedTabs for TestHost {
    fn follow_there(&self, bin: &Path) {
        self.tell("follow", bin.display());
    }

    fn follows_there(&self, _bin: &Path) -> bool {
        self.follows.get()
    }

    fn begin(&self) {}

    fn began(&self, _thread: Option<String>, _entry: Option<&TabEntry>) {}

    fn began_there(&self, _bin: &Path, _thread: Option<String>, _entry: Option<&TabEntry>) {}

    fn tab_start(&self, _thread: Option<&str>, _agent: &str, _folder: &Path) -> Option<TabStart> {
        None
    }

    fn tab_start_there(&self, _client: &Client, _bin: &Path, _thread: Option<&str>, _agent: &str) -> Option<TabStart> {
        None
    }

    fn open_key(&self, local: &Local) -> String {
        format!("open-{local:?}")
    }

    fn open_refused(&self, _local: &Local) {}
}
