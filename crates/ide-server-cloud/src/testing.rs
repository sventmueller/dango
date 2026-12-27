//! A server of the iPhone's side alone and what its Macs and agents tell it, for the tests of the server too.

use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, Weak};

use ide_ci::HostRule;
use ide_companion::{AgentOffer, Backing, Device, Kind, Report, ReportedTab, ReportedWorkspace, Status};
use ide_core::LockIgnoringPoison;
use ide_core::explain::Explained;
use ide_server_agents::agents::{self, Agents};
use ide_server_agents::sessions::Agent;
use ide_server_common::clients::Clients;
use ide_server_factory::{OrderAnswer, OrderCall};
use ide_server_tabs::Tabs;
use ide_server_tabs::opening::{NotOpened, Opened};
use ide_server_tabs::place::Place;
use ide_server_tabs::workspace_list::Asker;
use ide_server_terminals::Terminals;
use ide_session::Prompt;
use ide_thread::actor::Actor;
use ide_thread::{Thread, ThreadId, Update};
use ide_wire::{NewWorkspace, Opening, Reply};

use crate::companion::{Companion, Identity};
use crate::host::Admitted;
use crate::prompt_lines;

/// Answers a call about the orders of a folder in place of a Software Factory.
pub type Orders = Box<dyn Fn(&Path, OrderCall) -> Option<OrderAnswer> + Send + Sync>;

/// Tabs, terminals, agent sessions and clients of a server that opens no tabs and keeps no list of its own.
pub struct Server {
    tabs: Tabs,
    connected: Clients,
    terminals: Terminals,
    agents: Agents,
    companion: Companion,
    orders: OnceLock<Orders>,
    orders_off: Mutex<Option<&'static str>>,
}

impl Server {
    pub fn new() -> Arc<Server> {
        Arc::new_cyclic(|me: &Weak<Server>| Server {
            tabs: Tabs::default(),
            connected: Clients::default(),
            terminals: Terminals::new(me.clone()),
            agents: Agents::new(me.clone()),
            companion: Companion::default(),
            orders: OnceLock::new(),
            orders_off: Mutex::default(),
        })
    }

    pub fn tabs(&self) -> &Tabs {
        &self.tabs
    }

    pub fn terminals(&self) -> &Terminals {
        &self.terminals
    }

    pub fn agents(&self) -> &Agents {
        &self.agents
    }

    pub fn connected(&self) -> &Clients {
        &self.connected
    }

    pub fn companion(&self) -> &Companion {
        &self.companion
    }

    /// Has `orders` answer in place of a Software Factory from now on.
    pub fn answer_orders(&self, orders: Orders) {
        let _ = self.orders.set(orders);
    }

    /// Runs no Software Factory, for `why`.
    pub fn orders_are_off(&self, why: &'static str) {
        *self.orders_off.lock_ignoring_poison() = Some(why);
    }
}

fn none_here() -> Explained {
    Explained("this server opens no tabs".into())
}

impl ide_server_terminals::Host for Server {
    fn terminals(&self) -> &Terminals {
        &self.terminals
    }

    fn tabs(&self) -> &Tabs {
        &self.tabs
    }

    fn connected(&self) -> &Clients {
        &self.connected
    }
}

impl agents::Host for Server {
    fn tabs(&self) -> &Tabs {
        &self.tabs
    }

    fn connected(&self) -> &Clients {
        &self.connected
    }

    fn agents(&self) -> &Agents {
        &self.agents
    }

    fn start_tab(&self, _: &str, _: &Actor) -> Result<Option<u64>, Explained> {
        Err(none_here())
    }

    fn prompt_goes(&self, key: &str, session: u64, print: &str, thread: &Thread) {
        self.companion.prompted().note(key, session, print, thread);
    }

    fn prompt_waits(&self, key: &str, prompt: &Prompt) {
        prompt_lines::note_waiting(self.companion.once(), key, prompt);
    }
}

impl crate::Host for Server {
    fn companion(&self) -> &Companion {
        &self.companion
    }

    fn tabs(&self) -> &Tabs {
        &self.tabs
    }

    fn terminals(&self) -> &Terminals {
        &self.terminals
    }

    fn agents(&self) -> &Agents {
        &self.agents
    }

    fn connected(&self) -> &Clients {
        &self.connected
    }

    fn try_enter(&self) -> Option<Admitted> {
        Some(Box::new(()))
    }

    fn ci_rules(&self) -> Vec<HostRule> {
        Vec::new()
    }

    fn open_tab(
        &self,
        _: &Place,
        _: Opening,
        _: Option<String>,
        _: (Option<String>, &Actor),
    ) -> Result<Opened, NotOpened> {
        Err(none_here().into())
    }

    fn start_tab(&self, _: &str, _: &Actor) -> Result<Opened, NotOpened> {
        Err(none_here().into())
    }

    fn close_tab(&self, _: &str, _: &Actor) -> Reply {
        Reply::refused(none_here().0)
    }

    fn create_workspace(&self, _: NewWorkspace, _: &Asker) -> Reply {
        Reply::refused("this server keeps no list")
    }

    fn remove_workspace(&self, _: &str, _: bool, _: &Asker) -> Reply {
        Reply::refused("this server keeps no list")
    }

    fn trust_workspace(&self, _: &str, _: bool, _: &Asker) -> Reply {
        Reply::refused("this server keeps no list")
    }

    fn orders(&self, root: &Path, call: OrderCall) -> Option<OrderAnswer> {
        self.orders.get()?(root, call)
    }

    fn runs_orders(&self) -> bool {
        self.orders.get().is_some()
    }

    fn orders_off(&self) -> Option<&'static str> {
        *self.orders_off.lock_ignoring_poison()
    }
}

/// So a test hands its server on as it holds it.
impl<H: crate::Host> crate::Host for Arc<H> {
    fn companion(&self) -> &Companion {
        (**self).companion()
    }

    fn tabs(&self) -> &Tabs {
        (**self).tabs()
    }

    fn terminals(&self) -> &Terminals {
        (**self).terminals()
    }

    fn agents(&self) -> &Agents {
        (**self).agents()
    }

    fn connected(&self) -> &Clients {
        (**self).connected()
    }

    fn try_enter(&self) -> Option<Admitted> {
        (**self).try_enter()
    }

    fn ci_rules(&self) -> Vec<HostRule> {
        (**self).ci_rules()
    }

    fn open_tab(
        &self,
        place: &Place,
        opening: Opening,
        title: Option<String>,
        keyed: (Option<String>, &Actor),
    ) -> Result<Opened, NotOpened> {
        (**self).open_tab(place, opening, title, keyed)
    }

    fn start_tab(&self, tab: &str, by: &Actor) -> Result<Opened, NotOpened> {
        (**self).start_tab(tab, by)
    }

    fn close_tab(&self, tab: &str, by: &Actor) -> Reply {
        (**self).close_tab(tab, by)
    }

    fn create_workspace(&self, new: NewWorkspace, by: &Asker) -> Reply {
        (**self).create_workspace(new, by)
    }

    fn remove_workspace(&self, id: &str, stop: bool, by: &Asker) -> Reply {
        (**self).remove_workspace(id, stop, by)
    }

    fn trust_workspace(&self, id: &str, trusted: bool, by: &Asker) -> Reply {
        (**self).trust_workspace(id, trusted, by)
    }

    fn orders(&self, root: &Path, call: OrderCall) -> Option<OrderAnswer> {
        (**self).orders(root, call)
    }

    fn runs_orders(&self) -> bool {
        (**self).runs_orders()
    }

    fn orders_off(&self) -> Option<&'static str> {
        (**self).orders_off()
    }
}

/// Who a server on `device` is to the iPhone.
pub fn identity(device: Device) -> Identity {
    Identity {
        prefix: "abc.def.0".into(),
        name: "Studio".into(),
        device,
    }
}

/// Agent session `id` of `agent` in `cwd`, with the agent's own id `session` and `title` when given.
pub fn agent(id: u64, agent: &str, cwd: &str, session: Option<&str>, title: &str) -> Agent {
    let mut thread = Thread::new(ThreadId::new(), agent, cwd);
    if let Some(session) = session {
        thread.apply(Update::Session(session.into()));
    }
    thread.apply(Update::Title(title.into()));
    Agent {
        id,
        thread,
        finished: 0,
    }
}

/// The tab `client` of `kind` as a Mac client reports it, with `backing` behind it.
pub fn tab(client: &str, kind: Kind, backing: Backing) -> ReportedTab {
    ReportedTab {
        client: client.into(),
        kind,
        title: format!("tab {client}"),
        detail: format!("detail {client}"),
        status: Status::Waiting,
        agent: None,
        finished: 3,
        backing,
        thread: None,
        modes: Vec::new(),
        sandboxed: false,
        command: None,
        tab: None,
    }
}

/// What a Mac client reports of its window of `/w/app`, with `tabs`.
pub fn report(tabs: Vec<ReportedTab>) -> Report {
    Report {
        workspaces: vec![ReportedWorkspace {
            client: "local-app".into(),
            folder: "/w/app".into(),
            name: "app".into(),
            path: "~/app".into(),
            trusted: true,
            agents: vec![AgentOffer {
                id: "gemini".into(),
                name: "Gemini".into(),
            }],
            tabs,
            ..ReportedWorkspace::default()
        }],
        companion: true,
        accounts: None,
    }
}
