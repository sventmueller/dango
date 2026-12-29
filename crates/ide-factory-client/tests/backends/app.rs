//! An app without windows that holds a runtime of its own and reaches the one of a served hub.

use std::cell::{Cell, OnceCell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use ide_agent::{Config, Diagnostics, Endpoint, ModelChoice};
use ide_agent_host::reach::Sessions;
use ide_core::explain::Explained;
use ide_factory::OrderId;
use ide_factory_client::{Back, Calls, Host, OWN, Return, Route};
use ide_leitstand::model::detail::ForgeAccess;
use ide_leitstand::{Leitstand, MainBound, MainThread};
use ide_remote::path_map::PathMap;
use ide_server_client::Client;
use ide_session::{Command, Driver, Launch, LaunchError, Reply, SessionId};

/// The app: its server's connection, and the machine of one remote workspace, which the same server stands for.
#[derive(Default)]
pub(crate) struct App {
    leitstand: Leitstand,
    calls: Calls,
    back: OnceCell<Back>,
    pub(crate) client: RefCell<Option<Arc<Client>>>,
    /// The remote workspace's copy and where it is on its machine.
    pub(crate) copy: OnceCell<(PathBuf, PathMap)>,
    pub(crate) blocked: RefCell<Option<String>>,
    /// How often the views of a folder were told to look again.
    pub(crate) told: Rc<Cell<usize>>,
    /// The drafts whose start had an outcome, with why it did not start.
    pub(crate) starts: RefCell<Vec<(String, Option<Vec<String>>)>>,
}

struct Way(MainBound<Weak<App>>);

impl Return for Way {
    fn with(&self, f: &mut dyn FnMut(&dyn Host)) {
        if let Some(app) = MainThread::new().and_then(|mtm| self.0.get(mtm).upgrade()) {
            f(&*app);
        }
    }
}

impl App {
    pub(crate) fn start(mtm: MainThread) -> Rc<App> {
        let app = Rc::new(App::default());
        let _ = app.back.set(Back::new(Way(MainBound::new(Rc::downgrade(&app), mtm))));
        let host: Weak<dyn ide_leitstand::Host> = Rc::downgrade(&app) as Weak<App>;
        app.leitstand.bind(host, Arc::new(Services), 0, mtm);
        let told = Rc::clone(&app.told);
        app.leitstand.listen(move |_| told.set(told.get() + 1));
        app
    }

    /// Takes `client` as the connection to the server, as the app does with a new one; `None` as one that ended.
    pub(crate) fn connect(&self, client: Option<Arc<Client>>) {
        if let Some(client) = &client {
            let back = self.factory_back();
            client.on_event(move |event| {
                if matches!(event, Some(ide_wire::Event::Addon { .. })) {
                    let back = back.clone();
                    ide_core::main_thread::main_soon(move || {
                        back.with(|cx| cx.factory_calls().outdate());
                    });
                }
            });
        }
        self.client.replace(client);
        self.calls.forget();
    }
}

impl ide_leitstand::Host for App {
    fn leitstand(&self) -> &Leitstand {
        &self.leitstand
    }
}

impl ide_leitstand::WindowsHost for App {
    fn shows(&self, _root: &Path) -> bool {
        true
    }
    fn refresh_activity(&self, _root: &Path) {}
    fn notify(&self, _root: &Path, _order: &OrderId, _title: String, _body: &str) {}
}

impl ide_leitstand::ViewsHost for App {
    fn session_fed(&self, _id: SessionId) {}
    fn draft_started(&self, _root: &Path, draft: &str, outcome: Result<OrderId, Vec<String>>) {
        self.starts.borrow_mut().push((draft.to_owned(), outcome.err()));
    }
}

impl ide_leitstand::SleepHost for App {
    fn watch_sleep(&self, _changed: Box<dyn Fn(bool)>) -> Box<dyn std::any::Any> {
        Box::new(())
    }
}

impl Host for App {
    fn factory_calls(&self) -> &Calls {
        &self.calls
    }

    fn factory_back(&self) -> Back {
        self.back.get().cloned().unwrap_or_else(Back::nowhere)
    }

    fn factory_route(&self, root: &Path) -> Option<Route> {
        let copy = self.copy.get().filter(|(copy, _)| copy == root);
        Some(Route {
            client: self.client.borrow().clone()?,
            map: copy.map(|(_, map)| map.clone()),
            lane: if copy.is_some() { 0 } else { OWN },
        })
    }

    fn factory_needed(&self, _root: &Path) {}

    fn factory_client(&self, _lane: u64) -> Option<Arc<Client>> {
        self.client.borrow().clone()
    }

    fn factory_blocked(&self, _root: &Path) -> Option<String> {
        self.blocked.borrow().clone()
    }

    fn local_sessions(&self) -> Rc<dyn Sessions> {
        Rc::new(NoSessions)
    }

    fn served_session(&self, _route: &Route, there: SessionId) -> (SessionId, Rc<dyn Sessions>) {
        (there, Rc::new(NoSessions))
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

/// The services of both runtimes: every folder is trusted, no agent is installed and no remote is known.
pub(crate) struct Services;

impl ide_leitstand::LoginHost for Services {
    fn login(&self) -> Option<&'static [(String, String)]> {
        static LOGIN: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();
        Some(LOGIN.get_or_init(|| vec![("PATH".into(), "/no/such/bin".into())]))
    }

    fn wait_login(&self, _timeout: Duration) -> Option<&'static [(String, String)]> {
        self.login()
    }

    fn git(&self) -> Option<ide_git::Git> {
        None
    }

    fn agent_account(
        &self,
        _: ide_session::accounts::Harness,
    ) -> Result<Option<ide_session::accounts::Chosen>, Explained> {
        Ok(None)
    }
}

impl ide_leitstand::TrustHost for Services {
    fn is_trusted(&self, _root: &Path) -> bool {
        true
    }
}

fn no_remote() -> ide_ci::Error {
    ide_ci::Error::NotFound {
        what: "a remote".into(),
    }
}

impl ide_leitstand::ForgeHost for Services {
    fn on_lane(&self, job: Box<dyn FnOnce() + Send>) -> bool {
        ide_core::thread::detach("backends-forge", job).is_ok()
    }
    fn client(&self, _root: &Path) -> Result<ide_ci::Client, ide_ci::Error> {
        Err(no_remote())
    }
    fn remote_client(&self, _root: &Path) -> Result<(String, ide_ci::Client), ide_ci::Error> {
        Err(no_remote())
    }
    fn access(&self, _root: &Path) -> ForgeAccess {
        ForgeAccess::NoRemote
    }
    fn default_branch(&self, _root: &Path) -> Option<ide_factory::ids::BranchName> {
        None
    }
}

impl ide_leitstand::LimitedHost for Services {}

impl ide_leitstand::OwnAgentHost for Services {
    fn own_choice(&self) -> Option<(ModelChoice, Endpoint)> {
        None
    }

    fn own_config(
        &self,
        _thread: ide_thread::ThreadId,
        _root: &Path,
        _choice: &ModelChoice,
        _diagnostics: Arc<dyn Diagnostics>,
    ) -> Result<Config, Explained> {
        Err(Explained("no own agent".into()))
    }
}
