use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, Weak};

use ide_agent_host::notify::Notifier;
use ide_core::LockIgnoringPoison;
use ide_core::clock::now_ms;
use ide_wire::{Capabilities, ClientInfo, Content, Event, OrdersInfo, Status, capability};

use crate::agents::Agents;
use crate::clients::{Client, Clients};
use crate::cloud::companion::{Companion, Identity};
use crate::factory::Slot;
use crate::restart_gate::Gate;
use crate::tabs::Tabs;
use crate::terminals::Terminals;
use crate::work::Work;

mod factory;
mod hosts;
mod restart;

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
    clients: Clients,
    end: Box<dyn Fn(Ending) + Send + Sync>,
    watchers: Mutex<Vec<Box<dyn Fn() + Send + Sync>>>,
    work: Work,
    network: crate::net::Network,
    cloud: Mutex<Option<CloudReport>>,
    factory: Slot,
    ci_hosts: crate::ci_hosts::CiHosts,
    accounts: crate::accounts::Accounts,
    automations: Arc<crate::automation_book::Automations>,
    connectors: crate::tool_book::Connectors,
    central: Arc<crate::central_book::Central>,
    links: Arc<crate::linked_book::Links>,
    mac_sources: crate::mac_sources_book::MacSources,
    mac_control: crate::mac_control_book::MacControl,
    companion: Companion,
    gate: Gate,
    tool_server: crate::tool_book::ToolServer,
}

type CloudReport = Box<dyn Fn() -> ide_wire::CloudInfo + Send + Sync>;

impl Hub {
    /// A hub of a server at `version`; `end` ends the process, after the hub told its clients.
    pub fn new(version: &str, end: impl Fn(Ending) + Send + Sync + 'static) -> Arc<Hub> {
        let started_ms = now_ms();
        let hub = Arc::new_cyclic(|me: &Weak<Hub>| Hub {
            instance: format!("{}-{started_ms}", std::process::id()),
            version: version.to_string(),
            started_ms,
            build: std::env::current_exe()
                .map(|exe| crate::build_stamp::build_stamp(&exe))
                .unwrap_or_default(),
            clients: Clients::default(),
            end: Box::new(end),
            watchers: Mutex::new(Vec::new()),
            work: Work::new(Terminals::new(me.clone()), Agents::new(me.clone())),
            network: crate::net::Network::new(),
            cloud: Mutex::new(None),
            factory: Slot::default(),
            ci_hosts: crate::ci_hosts::CiHosts::default(),
            accounts: crate::accounts::Accounts::default(),
            automations: Arc::default(),
            connectors: crate::tool_book::Connectors::default(),
            central: Arc::default(),
            links: Arc::default(),
            mac_sources: crate::mac_sources_book::MacSources::default(),
            mac_control: crate::mac_control_book::MacControl::default(),
            companion: Companion::default(),
            gate: Gate::default(),
            tool_server: crate::tool_book::ToolServer::default(),
        });
        let listening = Arc::downgrade(&hub);
        hub.tabs().on_list_changed(move |revision| {
            if let Some(hub) = listening.upgrade() {
                hub.clients.broadcast(&Event::WorkspacesChanged { revision });
                hub.companion.changed();
            }
        });
        let listening = Arc::downgrade(&hub);
        hub.tabs().on_tabs_changed(move |workspace, revision| {
            if let Some(hub) = listening.upgrade() {
                hub.clients.broadcast(&Event::TabsChanged {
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
        let off = self.factory.off_why().map(str::to_owned);
        let orders = (off.is_some() || self.factory.is_installed()).then(|| Content::of(&OrdersInfo { off }));
        [(capability::CLOUD, cloud), (capability::ORDERS, orders)]
            .into_iter()
            .filter_map(|(addon, said)| Some((addon.to_owned(), said?.ok()?)))
            .collect()
    }

    /// The clients that finished their handshake.
    pub fn clients(&self) -> Vec<ClientInfo> {
        self.clients.infos()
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
                if !hub.clients.is_empty() {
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
        self.agents().flush_once();
        self.tabs().flush();
        self.tool_server().proofs.flush();
        self.companion.once().flush();
        self.clients.broadcast(&Event::Ending);
        self.tool_server().code.close();
        (self.end)(ending);
    }

    /// Posts the notices of the agent sessions through `notifier` while no Mac client is connected; the server app
    /// installs the system's notifications, a server without them logs each notice. What comes in the quiet hours of the
    /// central workspace waits for their end.
    pub fn set_notifier(&self, notifier: Arc<dyn Notifier>) {
        self.agents().set_notifier(self.central.gate(notifier));
    }

    /// Posts through whatever [`Hub::set_notifier`] set last, for a part of the server that posts by itself.
    pub fn notices(self: &Arc<Hub>) -> Arc<dyn Notifier> {
        Arc::new(hosts::ThroughHub(Arc::downgrade(self)))
    }

    /// Lets the status report iCloud and push as `report` finds them; a server without a profile never sets it.
    pub fn report_cloud(&self, report: impl Fn() -> ide_wire::CloudInfo + Send + Sync + 'static) {
        *self.cloud.lock_ignoring_poison() = Some(Box::new(report));
    }

    fn cloud(&self) -> std::sync::MutexGuard<'_, Option<CloudReport>> {
        self.cloud.lock_ignoring_poison()
    }

    /// What the server offers its clients now.
    pub(crate) fn offers(&self) -> Capabilities {
        let mut offers =
            Capabilities::core().with(&[capability::PHONE, capability::WINDOW, capability::CI, capability::TOOLS]);
        if self.factory.may_run() {
            offers = offers.with(&[capability::ORDERS]);
        }
        if self.accounts.are_kept() {
            offers = offers.with(&[capability::ACCOUNTS]);
        }
        if self.automations.are_kept() {
            offers = offers.with(&[capability::AUTOMATIONS]);
        }
        if self.connectors.desk().is_some() {
            offers = offers.with(&[capability::CONNECTORS]);
        }
        if self.central.is_kept() {
            offers = offers.with(&[capability::CENTRAL]);
        }
        if self.links.are_kept() {
            offers = offers.with(&[capability::SERVERS]);
        }
        if self.mac_sources.are_kept() {
            offers = offers.with(&[capability::MAC_SOURCES]);
        }
        if self.mac_control.is_kept() {
            offers = offers.with(&[capability::MAC_CONTROL]);
        }
        if self.cloud().is_some() {
            offers = offers.with(&[capability::CLOUD]);
        }
        offers
    }

    pub(crate) fn terminals(&self) -> &Terminals {
        self.work.terminals()
    }

    /// The network listener, which devices paired with the server reach it through.
    pub fn network(&self) -> &crate::net::Network {
        &self.network
    }

    pub(crate) fn factory(&self) -> &Slot {
        &self.factory
    }

    pub(crate) fn ci_hosts(&self) -> &crate::ci_hosts::CiHosts {
        &self.ci_hosts
    }

    pub(crate) fn accounts(&self) -> &crate::accounts::Accounts {
        &self.accounts
    }

    pub(crate) fn automations(&self) -> &Arc<crate::automation_book::Automations> {
        &self.automations
    }

    pub(crate) fn connectors(&self) -> &crate::tool_book::Connectors {
        &self.connectors
    }

    pub(crate) fn central(&self) -> &Arc<crate::central_book::Central> {
        &self.central
    }

    pub(crate) fn links(&self) -> &Arc<crate::linked_book::Links> {
        &self.links
    }

    pub(crate) fn mac_control(&self) -> &crate::mac_control_book::MacControl {
        &self.mac_control
    }

    pub(crate) fn mac_sources(&self) -> &crate::mac_sources_book::MacSources {
        &self.mac_sources
    }

    /// Keeps the workspaces and tabs Mac clients report in `file`, the server's own state, starting with what it holds,
    /// and beside it the commands the iPhone sent and the user's CI host rules.
    pub fn keep_tabs(&self, file: std::path::PathBuf) {
        let now = ide_core::clock::now_ms_f64();
        let commands = file.with_file_name("server-commands.json");
        self.companion.once().keep_in(commands, now);
        let calls = file.with_file_name("server-session-calls.json");
        self.agents().keep_once_in(calls, now);
        let prompts = file.with_file_name("server-prompts");
        self.ci_hosts.keep_in(file.with_file_name("server-ci-hosts.json"));
        // Also where this server has no central workspace, as another on the same data folder may have one.
        self.tabs().keep_apart(&crate::central_book::folder(&file));
        self.tabs().keep_in(file);
        self.agents().keep_prompts_in(prompts, || self.gate.enter());
    }

    /// Gives the iPhone's bridge who the server is, as the server app finds it on a Mac.
    pub fn set_companion_identity(&self, identity: Identity) {
        self.companion.set_identity(identity);
    }

    /// The unsaved files of the workspace of `folder` as its Mac client reported them; `None` while no client has it
    /// open, which means there is no information.
    pub fn unsaved(&self, folder: &std::path::Path) -> Option<Vec<std::path::PathBuf>> {
        self.tabs().unsaved(folder)
    }

    /// The trusted folders of this machine whose orders run without the app, as the kept workspaces name them.
    pub fn order_folders(&self) -> Vec<std::path::PathBuf> {
        self.tabs().kept().order_folders()
    }

    /// What runs in the server.
    pub(crate) fn work(&self) -> &Work {
        &self.work
    }

    pub(crate) fn tabs(&self) -> &Tabs {
        self.work.tabs()
    }

    pub(crate) fn companion(&self) -> &Companion {
        &self.companion
    }

    pub(crate) fn tool_server(&self) -> &crate::tool_book::ToolServer {
        &self.tool_server
    }

    pub(crate) fn connected(&self) -> &Clients {
        &self.clients
    }

    pub(crate) fn agents(&self) -> &Agents {
        self.work.agents()
    }

    pub(crate) fn remove(&self, id: u64) {
        self.agents().forget(id);
        self.tabs().client_gone(id);
        self.companion.changed();
        self.central.stir();
        self.factory.client_left(id);
        let gone = self.clients.remove(id);
        self.tool_server().code.app_left(id);
        // The last report of a client with windows replaces another's, so those that stay say again what they show.
        if gone.as_ref().is_some_and(|client| client.has_windows()) {
            (self.clients).tell_windows(capability::WINDOW, &ide_companion::wire::WindowEvent::ReportAgain);
        }
        if gone.is_some_and(|client| client.info().is_some()) {
            self.clients_changed();
        }
    }

    pub(crate) fn greeted(&self, client: &dyn Client) {
        self.clients_changed();
        for event in self.terminals().fronts() {
            client.send_event(event);
        }
    }

    fn clients_changed(&self) {
        self.clients.broadcast(&Event::Clients {
            clients: self.clients(),
        });
        for watcher in self.watchers.lock_ignoring_poison().iter() {
            watcher();
        }
    }
}
