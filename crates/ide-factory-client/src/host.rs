//! What the backends ask of the app that holds them, and the way back to it from other threads.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use ide_agent_host::reach::{Sessions, Unreached};
use ide_core::lane::Serial;
use ide_remote::path_map::PathMap;
use ide_server_client::Client;
use ide_session::SessionId;
use serde_json::Value;

use crate::kept::Answers;
use crate::unsaved::Unsaved;

pub(crate) type Done = Box<dyn FnOnce(&dyn Host, Result<Value, Unreached>)>;

/// The lanes, the calls that wait for their answer by number, the answers kept for reads, and the changes to drafts no
/// server confirmed yet.
#[derive(Default)]
pub struct Calls {
    pub(crate) lanes: RefCell<HashMap<u64, Serial>>,
    pub(crate) waiting: RefCell<HashMap<u64, Done>>,
    pub(crate) next: Cell<u64>,
    pub(crate) kept: Answers,
    pub(crate) unsaved: Unsaved,
}

impl Calls {
    /// The factory said that its orders changed, which an answer under way may not know yet.
    pub fn outdate(&self) {
        self.kept.outdate();
    }

    /// Forgets the answers kept for reads, as when a server came or went; changes to drafts stay until one took them.
    pub fn forget(&self) {
        self.kept.forget();
        self.unsaved.resend();
    }
}

/// The app as the backends reach it, handed along on the main thread; its Leitstand runs the orders of the folders no
/// server runs and tells every folder's views of changes.
pub trait Host: ide_leitstand::Host {
    fn factory_calls(&self) -> &Calls;
    /// The way back to this host for work that answers later.
    fn factory_back(&self) -> Back;
    /// The server that runs the orders of `root` while it answers; where there is no connection to it yet, one is made
    /// and the folder's views look again once it answers.
    fn factory_route(&self, root: &Path) -> Option<Route>;
    /// The user asks something of the orders of `root`, so its server starts again where they had ended it.
    fn factory_needed(&self, root: &Path);
    /// The connection there is now to the server of lane `lane`.
    fn factory_client(&self, lane: u64) -> Option<Arc<Client>>;
    /// Why the server that would run the orders of `root` cannot: it is missing, may run nothing, or has to be updated,
    /// in the user's words.
    fn factory_blocked(&self, root: &Path) -> Option<String>;
    /// The registry of the app's own runtime as the AI tabs reach it.
    fn local_sessions(&self) -> Rc<dyn Sessions>;
    /// The tabs' id of session `there` of the factory `route` leads to, and its registry as they reach it.
    fn served_session(&self, route: &Route, there: SessionId) -> (SessionId, Rc<dyn Sessions>);
}

/// The server that runs a folder's orders, over the connection there is now.
#[derive(Clone)]
pub struct Route {
    pub client: Arc<Client>,
    /// The paths of the remote workspace's copy there; `None` for the app's own server, which has the same.
    pub map: Option<PathMap>,
    /// The server's lane: [`crate::OWN`] or the slot of its machine.
    pub lane: u64,
}

/// What leads from any thread back to the host on the main thread.
pub trait Return: Send + Sync {
    /// Runs `f` with the host, on the main thread and while the app runs; else `f` does not run.
    fn with(&self, f: &mut dyn FnMut(&dyn Host));
}

/// The way back from other threads to the host on the main thread, which work carries instead of looking the host up
/// when its answer arrives.
#[derive(Clone)]
pub struct Back(Arc<dyn Return>);

impl Back {
    pub fn new(way: impl Return + 'static) -> Back {
        Back(Arc::new(way))
    }

    /// A way that leads to no host, as before the app is bound.
    pub fn nowhere() -> Back {
        struct Nowhere;
        impl Return for Nowhere {
            fn with(&self, _f: &mut dyn FnMut(&dyn Host)) {}
        }
        Back::new(Nowhere)
    }

    /// Runs `f` with the host, on the main thread and while the app runs.
    pub fn with<R>(&self, f: impl FnOnce(&dyn Host) -> R) -> Option<R> {
        let mut f = Some(f);
        let mut result = None;
        self.0.with(&mut |cx| {
            if let Some(f) = f.take() {
                result = Some(f(cx));
            }
        });
        result
    }
}
