//! A host without an app or a server, and served hubs, for this crate's tests.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use ide_agent_host::reach::Sessions;
use ide_core::testing::Scratch;
use ide_factory::OrderId;
use ide_leitstand::Leitstand;
use ide_server::factory::Factory;
use ide_server_client::Client;
use ide_session::{Command, Driver, Launch, LaunchError, Reply, SessionId};

use crate::{Back, Calls, Host, Route};

/// A host whose runtime no app bound, that reaches no server and whose way back leads nowhere.
#[derive(Default)]
pub(crate) struct TestHost {
    leitstand: Leitstand,
    calls: Calls,
}

impl ide_leitstand::Host for TestHost {
    fn leitstand(&self) -> &Leitstand {
        &self.leitstand
    }
}

impl ide_leitstand::WindowsHost for TestHost {
    fn shows(&self, _root: &Path) -> bool {
        true
    }
    fn refresh_activity(&self, _root: &Path) {}
    fn notify(&self, _root: &Path, _order: &OrderId, _title: String, _body: &str) {}
}

impl ide_leitstand::ViewsHost for TestHost {
    fn session_fed(&self, _id: SessionId) {}
    fn draft_started(&self, _root: &Path, _draft: &str, _outcome: Result<OrderId, Vec<String>>) {}
}

impl ide_leitstand::SleepHost for TestHost {
    fn watch_sleep(&self, _changed: Box<dyn Fn(bool)>) -> Box<dyn std::any::Any> {
        Box::new(())
    }
}

impl Host for TestHost {
    fn factory_calls(&self) -> &Calls {
        &self.calls
    }
    fn factory_back(&self) -> Back {
        Back::nowhere()
    }
    fn factory_route(&self, _root: &Path) -> Option<Route> {
        None
    }
    fn factory_client(&self, _lane: u64) -> Option<Arc<Client>> {
        None
    }
    fn factory_blocked(&self, _root: &Path) -> Option<String> {
        None
    }
    fn local_sessions(&self) -> Rc<dyn Sessions> {
        Rc::new(NoSessions)
    }
    fn served_session(&self, _route: &Route, number: u64) -> (SessionId, Rc<dyn Sessions>) {
        (SessionId::new(number), Rc::new(NoSessions))
    }
}

struct NoSessions;

impl Sessions for NoSessions {
    fn command(&self, _session: SessionId, _command: Command) -> Option<Reply> {
        None
    }
    fn with_local_driver(&self, _session: SessionId, _f: &mut dyn FnMut(&mut Driver)) -> bool {
        false
    }
    fn start(&self, _launch: Launch) -> Result<SessionId, LaunchError> {
        Err(LaunchError::Start(String::new()))
    }
    fn end(&self, _session: SessionId) {}
}

/// A client of a served hub without a factory; the folder must outlive it.
pub(crate) fn client(name: &str) -> (Scratch, Arc<Client>) {
    served(name, None)
}

/// A client of a served hub with `factory`.
pub(crate) fn factory_client(name: &str, factory: Arc<dyn Factory>) -> (Scratch, Arc<Client>) {
    served(name, Some(factory))
}

fn served(name: &str, factory: Option<Arc<dyn Factory>>) -> (Scratch, Arc<Client>) {
    let dir = Scratch::new(name);
    let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let hub = ide_server::Hub::new("9.9.9", |_| {});
    if let Some(factory) = factory {
        hub.set_factory(factory);
    }
    ide_server::serve(endpoint.listen().unwrap(), hub).unwrap();
    let client = Client::connect(&endpoint, ide_wire::ClientKind::Mac, "1").unwrap();
    (dir, Arc::new(client))
}
