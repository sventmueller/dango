use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use ide_core::LockIgnoringPoison;
use ide_core::clock::now_ms;
use ide_wire::{Capabilities, ClientInfo, Content, Event, OrdersInfo, Status, capability};

use crate::agents::Agents;
use crate::connection::Connection;
use crate::terminals::Terminals;

/// How the server ends, which the process around the hub carries out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// For good, as the menu bar item's "Quit" or `ide-server stop` asks.
    Quit,
    /// To start again at once, as an update needs.
    Restart,
}

/// The server's state: who is connected, and how to end.
pub struct Hub {
    instance: String,
    version: String,
    started_ms: u64,
    build: String,
    clients: Mutex<HashMap<u64, Arc<Connection>>>,
    next_client: AtomicU64,
    end: Box<dyn Fn(Ending) + Send + Sync>,
    watchers: Mutex<Vec<Box<dyn Fn() + Send + Sync>>>,
    terminals: Terminals,
    agents: Agents,
    network: crate::net::Network,
    cloud: Mutex<Option<CloudReport>>,
    factory: crate::factory::Slot,
    ci_hosts: crate::ci_hosts::CiHosts,
    tabs: crate::tabs::Tabs,
    companion: crate::bridge::Companion,
    gate: crate::restart_gate::Gate,
}

type CloudReport = Box<dyn Fn() -> ide_wire::CloudInfo + Send + Sync>;

impl Hub {
    /// A hub of a server at `version`; `end` ends the process, after the hub told its clients.
    pub fn new(version: &str, end: impl Fn(Ending) + Send + Sync + 'static) -> Arc<Hub> {
        let started_ms = now_ms();
        let hub = Arc::new_cyclic(|me| Hub {
            instance: format!("{}-{started_ms}", std::process::id()),
            version: version.to_string(),
            started_ms,
            build: std::env::current_exe()
                .map(|exe| crate::build_stamp(&exe))
                .unwrap_or_default(),
            clients: Mutex::new(HashMap::new()),
            next_client: AtomicU64::new(1),
            end: Box::new(end),
            watchers: Mutex::new(Vec::new()),
            terminals: Terminals::new(me.clone()),
            agents: Agents::new(me.clone()),
            network: crate::net::Network::new(),
            cloud: Mutex::new(None),
            factory: crate::factory::Slot::default(),
            ci_hosts: crate::ci_hosts::CiHosts::default(),
            tabs: crate::tabs::Tabs::default(),
            companion: crate::bridge::Companion::default(),
            gate: crate::restart_gate::Gate::default(),
        });
        let listening = Arc::downgrade(&hub);
        hub.tabs.on_list_changed(move |revision| {
            if let Some(hub) = listening.upgrade() {
                hub.broadcast(&Event::WorkspacesChanged { revision });
                hub.companion.changed();
            }
        });
        let listening = Arc::downgrade(&hub);
        hub.tabs.on_tabs_changed(move |workspace, revision| {
            if let Some(hub) = listening.upgrade() {
                hub.broadcast(&Event::TabsChanged {
                    workspace: workspace.to_owned(),
                    revision,
                });
                hub.companion.changed();
            }
        });
        hub
    }

    /// Changes with every start of the server.
    pub fn instance(&self) -> &str {
        &self.instance
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn status(&self) -> Status {
        Status {
            instance: self.instance.clone(),
            version: self.version.clone(),
            pid: std::process::id(),
            started_ms: self.started_ms,
            now_ms: now_ms(),
            clients: self.clients(),
            build: self.build.clone(),
            running: Vec::new(),
            unknown: false,
            addons: self.addons(),
        }
    }

    /// What the add-ons say of themselves in the status.
    fn addons(&self) -> BTreeMap<String, Content> {
        let cloud = self.cloud().as_ref().map(|report| Content::of(&report()));
        let off = self.factory_off_why().map(str::to_owned);
        let orders = (off.is_some() || self.has_factory()).then(|| Content::of(&OrdersInfo { off }));
        [(capability::CLOUD, cloud), (capability::ORDERS, orders)]
            .into_iter()
            .filter_map(|(addon, said)| Some((addon.to_owned(), said?.ok()?)))
            .collect()
    }

    /// The clients that finished their handshake.
    pub fn clients(&self) -> Vec<ClientInfo> {
        let clients = self.clients.lock_ignoring_poison();
        let mut infos: Vec<(u64, ClientInfo)> = clients
            .iter()
            .filter_map(|(id, connection)| Some((*id, connection.info()?)))
            .collect();
        infos.sort_by_key(|(id, _)| *id);
        infos.into_iter().map(|(_, info)| info).collect()
    }

    /// Calls `watcher` whenever a client finished its handshake or went away, on the thread that noticed it.
    pub fn on_clients(&self, watcher: impl Fn() + Send + Sync + 'static) {
        self.watchers.lock_ignoring_poison().push(Box::new(watcher));
    }

    /// Ends the server once no client was connected for `idle`, as a self-test's server does so no run leaves one behind.
    pub fn end_when_idle(self: &Arc<Self>, idle: std::time::Duration) {
        let hub = Arc::downgrade(self);
        let spawned = std::thread::Builder::new().name("server-idle".into()).spawn(move || {
            let mut alone_since = std::time::Instant::now();
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                let Some(hub) = hub.upgrade() else { return };
                if !hub.clients.lock_ignoring_poison().is_empty() {
                    alone_since = std::time::Instant::now();
                } else if alone_since.elapsed() >= idle {
                    hub.end(Ending::Quit);
                    return;
                }
            }
        });
        if let Err(error) = spawned {
            ide_core::diag::report("server", format!("cannot start the idle watch: {error}"));
        }
    }

    /// Tells every client, then ends the server.
    pub fn end(&self, ending: Ending) {
        self.gate.close();
        self.agents.flush_once();
        self.companion.once().flush();
        self.broadcast(&Event::Ending);
        (self.end)(ending);
    }

    /// Posts the notices of the agent sessions through `notifier` while no Mac client is connected; the server app
    /// installs the system's notifications, a server without them logs each notice.
    pub fn set_notifier(&self, notifier: Arc<dyn ide_agent_host::notify::Notifier>) {
        self.agents.set_notifier(notifier);
    }

    /// Lets the status report iCloud and push as `report` finds them; a server without a profile never sets it.
    pub fn report_cloud(&self, report: impl Fn() -> ide_wire::CloudInfo + Send + Sync + 'static) {
        *self.cloud.lock_ignoring_poison() = Some(Box::new(report));
    }

    fn cloud(&self) -> std::sync::MutexGuard<'_, Option<CloudReport>> {
        self.cloud.lock_ignoring_poison()
    }

    /// What the server offers its clients now (E481).
    pub(crate) fn offers(&self) -> Capabilities {
        let mut offers = Capabilities::core().with(&[capability::PHONE, capability::WINDOW, capability::CI]);
        if self.may_have_factory() {
            offers = offers.with(&[capability::ORDERS]);
        }
        if self.cloud().is_some() {
            offers = offers.with(&[capability::CLOUD]);
        }
        offers
    }

    pub(crate) fn terminals(&self) -> &Terminals {
        &self.terminals
    }

    /// The network listener, which devices paired with the server reach it through.
    pub fn network(&self) -> &crate::net::Network {
        &self.network
    }

    pub(crate) fn factory_slot(&self) -> &crate::factory::Slot {
        &self.factory
    }

    /// The user's CI host rules.
    pub(crate) fn ci_hosts(&self) -> &crate::ci_hosts::CiHosts {
        &self.ci_hosts
    }

    /// Keeps the workspaces and tabs Mac clients report in `file`, the server's own state (E294), starting with what
    /// it holds, and beside it the commands the iPhone sent (E416) and the user's CI host rules.
    pub fn keep_tabs(&self, file: std::path::PathBuf) {
        let commands = file.with_file_name("server-commands.json");
        self.companion.once().keep_in(commands, crate::cloud::bridge::now_ms());
        let calls = file.with_file_name("server-session-calls.json");
        self.agents.keep_once_in(calls, crate::cloud::bridge::now_ms());
        let prompts = file.with_file_name("server-prompts");
        self.ci_hosts.keep_in(file.with_file_name("server-ci-hosts.json"));
        self.tabs.keep_in(file);
        self.agents.keep_prompts_in(prompts, &self.gate);
    }

    /// Gives the iPhone's bridge who the server is, as the server app finds it on a Mac.
    pub fn set_companion_identity(&self, identity: crate::bridge::Identity) {
        self.companion.set_identity(identity);
    }

    /// The unsaved files of the workspace of `folder` as its Mac client reported them; `None` while no client has it
    /// open, which means there is no information (E291).
    pub fn unsaved(&self, folder: &std::path::Path) -> Option<Vec<std::path::PathBuf>> {
        self.tabs.unsaved(folder)
    }

    /// The trusted folders of this machine whose orders run without the app, as the kept workspaces name them.
    pub fn order_folders(&self) -> Vec<std::path::PathBuf> {
        self.tabs.kept().order_folders()
    }

    pub(crate) fn tabs(&self) -> &crate::tabs::Tabs {
        &self.tabs
    }

    pub(crate) fn companion(&self) -> &crate::bridge::Companion {
        &self.companion
    }

    /// The connection of client `id`, while it lasts.
    pub(crate) fn client(&self, id: u64) -> Option<Arc<Connection>> {
        self.clients.lock_ignoring_poison().get(&id).cloned()
    }

    pub(crate) fn gate(&self) -> &crate::restart_gate::Gate {
        &self.gate
    }

    pub(crate) fn agents(&self) -> &Agents {
        &self.agents
    }

    pub(crate) fn add(&self, connection: Arc<Connection>) -> u64 {
        let id = self.next_client.fetch_add(1, Ordering::Relaxed);
        self.clients.lock_ignoring_poison().insert(id, connection);
        id
    }

    pub(crate) fn remove(&self, id: u64) {
        self.agents.forget(id);
        self.tabs.client_gone(id);
        self.companion.changed();
        self.factory_client_left(id);
        let gone = self.clients.lock_ignoring_poison().remove(&id);
        // The last report of a client with windows replaces another's, so those that stay say again what they show.
        if gone.as_ref().is_some_and(|connection| connection.has_windows()) {
            self.tell_windows(capability::WINDOW, &ide_companion::wire::WindowEvent::ReportAgain);
        }
        if gone.is_some_and(|connection| connection.info().is_some()) {
            self.clients_changed();
        }
    }

    pub(crate) fn greeted(&self, connection: &Connection) {
        self.clients_changed();
        for event in self.terminals.fronts() {
            connection.send_event(event);
        }
    }

    fn clients_changed(&self) {
        self.broadcast(&Event::Clients {
            clients: self.clients(),
        });
        for watcher in self.watchers.lock_ignoring_poison().iter() {
            watcher();
        }
    }

    /// The clients that show the user's windows, the newest first.
    pub(crate) fn window_clients(&self) -> Vec<Arc<Connection>> {
        let clients = self.clients.lock_ignoring_poison();
        let mut macs: Vec<(u64, Arc<Connection>)> = clients
            .iter()
            .filter(|(_, connection)| connection.has_windows())
            .map(|(id, connection)| (*id, Arc::clone(connection)))
            .collect();
        macs.sort_by_key(|(id, _)| std::cmp::Reverse(*id));
        macs.into_iter().map(|(_, connection)| connection).collect()
    }

    /// Tells every client that can `addon` its `event`.
    pub(crate) fn tell(&self, addon: &str, event: &impl serde::Serialize) {
        if let Some(event) = addon_event(addon, event) {
            self.broadcast(&event);
        }
    }

    /// [`Hub::tell`] for the clients that show the user's windows only.
    pub(crate) fn tell_windows(&self, addon: &str, event: &impl serde::Serialize) {
        let Some(event) = addon_event(addon, event) else {
            return;
        };
        for connection in self.window_clients() {
            connection.send_event(event.clone());
        }
    }

    /// Asks the clients that show the user's windows the question `call` of `addon`, the newest first, until one
    /// answers within `wait`; `None` when none did. Blocks, so never on a thread a client's answer needs.
    pub(crate) fn ask_windows(&self, addon: &str, call: &Content, wait: std::time::Duration) -> Option<Content> {
        (self.window_clients().iter()).find_map(|connection| {
            let (tell, heard) = std::sync::mpsc::channel();
            let answered = Box::new(move |answer| {
                let _ = tell.send(answer);
            });
            connection.ask(addon, call.clone(), wait, answered);
            heard.recv().ok().flatten()
        })
    }

    pub(crate) fn broadcast(&self, event: &Event) {
        let connections: Vec<Arc<Connection>> = self.clients.lock_ignoring_poison().values().cloned().collect();
        for connection in connections {
            connection.send_event(event.clone());
        }
    }
}

/// The `event` of `addon` as it travels.
fn addon_event(addon: &str, event: &impl serde::Serialize) -> Option<Event> {
    match Content::of(event) {
        Ok(event) => Some(Event::Addon {
            addon: addon.to_owned(),
            event,
        }),
        Err(error) => {
            ide_core::diag::report("server", format!("an event of `{addon}` was not told: {error}"));
            None
        }
    }
}
