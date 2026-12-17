use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use ide_core::LockIgnoringPoison;
use ide_wire::{ClientInfo, Event, Status};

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
    started: u64,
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
    tabs: crate::tabs::Tabs,
    companion: crate::bridge::Companion,
}

type CloudReport = Box<dyn Fn() -> ide_wire::CloudInfo + Send + Sync>;

impl Hub {
    /// A hub of a server at `version`; `end` ends the process, after the hub told its clients.
    pub fn new(version: &str, end: impl Fn(Ending) + Send + Sync + 'static) -> Arc<Hub> {
        let started = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let hub = Arc::new_cyclic(|me| Hub {
            instance: format!("{}-{started}", std::process::id()),
            version: version.to_string(),
            started,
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
            tabs: crate::tabs::Tabs::default(),
            companion: crate::bridge::Companion::default(),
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
            started: self.started,
            clients: self.clients(),
            build: self.build.clone(),
            icloud: self.cloud.lock_ignoring_poison().as_ref().map(|report| report()),
            factory_off: self.factory_off_why().map(str::to_owned),
            running: None,
            now_ms: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .and_then(|since| u64::try_from(since.as_millis()).ok()),
        }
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

    /// Keeps the workspaces and tabs Mac clients report in `file`, the server's own state (E294), starting with what
    /// it holds, and beside it the commands the iPhone sent (E416).
    pub fn keep_tabs(&self, file: std::path::PathBuf) {
        let commands = file.with_file_name("server-commands.json");
        self.companion.once().keep_in(commands, crate::cloud::bridge::now_ms());
        let calls = file.with_file_name("server-session-calls.json");
        self.agents.keep_once_in(calls, crate::cloud::bridge::now_ms());
        let prompts = file.with_file_name("server-prompts");
        self.tabs.keep_in(file);
        self.agents.keep_prompts_in(prompts);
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
        let was_known = self
            .clients
            .lock_ignoring_poison()
            .remove(&id)
            .is_some_and(|connection| connection.info().is_some());
        if was_known {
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
        self.broadcast(&Event::Clients(self.clients()));
        for watcher in self.watchers.lock_ignoring_poison().iter() {
            watcher();
        }
    }

    /// The Mac clients that finished their handshake, the newest first.
    pub(crate) fn mac_clients(&self) -> Vec<Arc<Connection>> {
        let clients = self.clients.lock_ignoring_poison();
        let mut macs: Vec<(u64, Arc<Connection>)> = clients
            .iter()
            .filter(|(_, connection)| {
                connection
                    .info()
                    .is_some_and(|info| info.kind == ide_wire::ClientKind::Mac)
            })
            .map(|(id, connection)| (*id, Arc::clone(connection)))
            .collect();
        macs.sort_by_key(|(id, _)| std::cmp::Reverse(*id));
        macs.into_iter().map(|(_, connection)| connection).collect()
    }

    /// Sends `event` to the Mac clients only; a client closes its connection on an event its build does not know, and
    /// iPhone builds lag behind the server's.
    pub(crate) fn tell_macs(&self, event: &Event) {
        for connection in self.mac_clients() {
            connection.send_event(event.clone());
        }
    }

    pub(crate) fn broadcast(&self, event: &Event) {
        let connections: Vec<Arc<Connection>> = self.clients.lock_ignoring_poison().values().cloned().collect();
        for connection in connections {
            connection.send_event(event.clone());
        }
    }
}

impl Hub {
    /// What ending the server would stop, by name, each once: agent sessions whose turn or delegated work runs and
    /// coding agents in front of its terminals. Asks the agents' thread, so never on a thread it waits for.
    pub fn running_work(&self) -> Vec<String> {
        let mut running: Vec<String> = (crate::cloud::state::agents(self).into_iter())
            .filter(|agent| agent.thread.busy() || ide_agent_host::finish::delegates(&agent.thread))
            .map(|agent| match agent.thread.title() {
                "" => agent.thread.agent().to_owned(),
                title => title.to_owned(),
            })
            .collect();
        for name in self.terminals().agents_in_front() {
            if !running.contains(&name) {
                running.push(name);
            }
        }
        running
    }
}
