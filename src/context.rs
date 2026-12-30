//! The app context (E97): the open objects, the work that runs and the app's state, which the app delegate creates and
//! hands to the window controllers by `Rc`. It is generic over `W`, the windows and what belongs to them, which `window`
//! fills in, so that nothing here names a window or a part. xtask/thread-locals.md lists what stays outside it and why.

use std::cell::{OnceCell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use dispatch2::MainThreadBound;
use ide_agent::{Keychain, Memory, Remembered, SecretStore};
use ide_leitstand::Leitstand;
use ide_secrets::Once;
use ide_ui_common::registry::Registry;
use ide_ui_common::workspace_host::{TabId, WindowId};
use ide_ui_editor::{EditorTextView, Kept, Neighbours};
use ide_window_model::calls::Calls;
use objc2::MainThreadMarker;

use crate::state::house::{self, Deferred, EarlyOpens, Health};
use crate::state::leitstand::Runtime;
use crate::state::panels::{Navigation, ProblemsPanels, Rotors, SitePreviews, Tasks};
use crate::state::records::{DataWatch, Looks, Saving, SettingsSync};
use crate::state::servers::{Asks, Browsing, CentralShown, Link, Lists, ServerTabs, Wake};
use crate::state::terminals::Terminals;
use crate::state::tool_server::ToolServer;

/// The file lists and the documents as they read.
#[derive(Default)]
struct FileViews {
    files: Rc<ide_ui_files::State>,
    previews: Rc<ide_ui_preview::State>,
}

/// Where the app writes down what its windows show: for the next launch, and for the iPhone.
#[derive(Default)]
struct Records {
    session: Saving,
    companion: Rc<ide_ui_companion::State>,
    iphones: Looks,
}

/// The stored secrets and the machines of the remote workspaces, which sign in with them.
#[derive(Default)]
struct Access<W: 'static> {
    secrets: Secrets,
    remotes: ide_ui_remote::Remotes,
    server: Link<AppContext<W>>,
    server_agents: Rc<ide_server_sessions::Agents>,
    server_wake: Wake,
    server_workspaces: Lists,
    server_asks: Asks<AppContext<W>>,
    server_tabs: ServerTabs,
    central: CentralShown,
    #[cfg(feature = "selftest")]
    mac_sources: crate::state::mac_sources::StandIn,
    #[cfg(feature = "selftest")]
    mac_control: crate::state::mac_sources::StandIn,
    servers: ide_servers::added::Servers,
    server_browsing: Browsing,
    trust: ide_window_model::trust::Questions,
}

/// What the app keeps beside its windows: the files asked to open before launch ended, the terminal command's calls,
/// the watch on its memory, the updates that wait for input to go first and the main thread's heartbeat with the
/// verbose log.
#[derive(Default)]
struct Housekeeping {
    early_opens: EarlyOpens,
    calls: Calls<(WindowId, TabId)>,
    memory: house::Memory,
    deferred: Deferred,
    health: Health,
}

/// The panels of a folder's tests, problems, containers, automations and CI runs, with the CI's log tabs, and the tasks
/// it runs.
#[derive(Default)]
struct ToolPanels {
    tasks: Tasks,
    tests: Rc<ide_ui_tests::State>,
    containers: Rc<ide_ui_containers::State>,
    automation: Rc<ide_ui_automation::State>,
    ci: Rc<ide_ui_ci::State>,
    problems: ProblemsPanels,
}

/// The editors of every window with what they show, git's panels, which they mark in, and the parts that the settings,
/// the agents and the tests use beside them; the editors hold the others' states.
struct Editing {
    git: Rc<ide_ui_git::State>,
    lsp: ide_ui_lsp::LspState,
    #[cfg(feature = "selftest")]
    exports: Rc<ide_ui_export::State>,
    #[cfg(feature = "dictation")]
    dictation: Rc<ide_ui_dictation::State>,
    editor: ide_ui_editor::State,
}

impl Default for Editing {
    fn default() -> Self {
        let git = Rc::default();
        let lsp = ide_ui_lsp::LspState::default();
        let exports = Rc::default();
        #[cfg(feature = "dictation")]
        let dictation = Rc::default();
        let shown = Neighbours {
            git: Rc::clone(&git),
            servers: lsp.clone(),
            exports: Rc::clone(&exports),
            #[cfg(feature = "dictation")]
            dictation: Rc::clone(&dictation),
        };
        Editing {
            git,
            lsp,
            #[cfg(feature = "selftest")]
            exports,
            #[cfg(feature = "dictation")]
            dictation,
            editor: ide_ui_editor::State::new(Kept::beside(shown)),
        }
    }
}

/// What follows the app's data folder: the settings sync and the watcher that reports outside changes.
#[derive(Default)]
struct DataFolder {
    settings_sync: SettingsSync,
    data_watch: DataWatch,
}

/// The app's open objects, running work and state.
#[derive(Default)]
pub(crate) struct AppContext<W: 'static> {
    windows: W,
    /// The way back to this context, once the app bound it.
    back: OnceCell<Back<W>>,
    records: Records,
    navigation: Navigation,
    settings: Rc<ide_ui_settings::State>,
    /// The user's shortcuts as the menus were built with them.
    keymap: RefCell<ide_keymap::Keymap>,
    editing: Editing,
    file_views: FileViews,
    site_previews: SitePreviews,
    data_folder: DataFolder,
    tool_panels: ToolPanels,
    terminals: Terminals,
    debug: Rc<ide_ui_debug::State>,
    factory_ui: Rc<ide_ui_factory::State>,
    debug_rotors: Rotors,
    browser: Rc<ide_ui_browser::State>,
    access: Access<W>,
    leitstand: Runtime,
    tool_server: ToolServer,
    feedback: house::Opened,
    housekeeping: Housekeeping,
}

impl<W: 'static> AppContext<W> {
    pub(crate) fn shell(&self) -> &W {
        &self.windows
    }

    /// The way back to this context for work that starts now.
    #[expect(
        clippy::expect_used,
        reason = "the app delegate binds the context at startup, before any window opens"
    )]
    pub(crate) fn back(&self) -> Back<W> {
        self.bound()
            .expect("the app delegate binds the context before any window opens")
    }

    /// The way back to this context, or none before the app bound it.
    pub(crate) fn bound(&self) -> Option<Back<W>> {
        self.back.get().cloned()
    }

    /// Lets work find its way back to `self`, once, as the app starts.
    pub(crate) fn bind(self: &Rc<Self>, mtm: MainThreadMarker) {
        let _ = self
            .back
            .set(Back(Arc::new(MainThreadBound::new(Rc::downgrade(self), mtm))));
    }

    pub(crate) fn session(&self) -> &Saving {
        &self.records.session
    }

    pub(crate) fn companion(&self) -> &Rc<ide_ui_companion::State> {
        &self.records.companion
    }

    pub(crate) fn navigation(&self) -> &Navigation {
        &self.navigation
    }

    pub(crate) fn tasks(&self) -> &Tasks {
        &self.tool_panels.tasks
    }

    pub(crate) fn activity(&self) -> &Rc<ide_ui_activity::State> {
        self.agent().activity()
    }

    pub(crate) fn settings(&self) -> &Rc<ide_ui_settings::State> {
        &self.settings
    }

    pub(crate) fn keymap(&self) -> &RefCell<ide_keymap::Keymap> {
        &self.keymap
    }

    pub(crate) fn editors(&self) -> &Registry<objc2::rc::Weak<EditorTextView>> {
        self.editing.editor.editors()
    }

    pub(crate) fn editor(&self) -> &ide_ui_editor::State {
        &self.editing.editor
    }

    pub(crate) fn previews(&self) -> &Rc<ide_ui_preview::State> {
        &self.file_views.previews
    }

    pub(crate) fn files(&self) -> &Rc<ide_ui_files::State> {
        &self.file_views.files
    }

    pub(crate) fn site_previews(&self) -> &SitePreviews {
        &self.site_previews
    }

    pub(crate) fn settings_sync(&self) -> &SettingsSync {
        &self.data_folder.settings_sync
    }

    pub(crate) fn data_watch(&self) -> &DataWatch {
        &self.data_folder.data_watch
    }

    pub(crate) fn tests(&self) -> &Rc<ide_ui_tests::State> {
        &self.tool_panels.tests
    }

    pub(crate) fn problems(&self) -> &ProblemsPanels {
        &self.tool_panels.problems
    }

    pub(crate) fn containers(&self) -> &Rc<ide_ui_containers::State> {
        &self.tool_panels.containers
    }

    pub(crate) fn automation(&self) -> &Rc<ide_ui_automation::State> {
        &self.tool_panels.automation
    }

    pub(crate) fn extensions(&self) -> &Rc<ide_ui_extensions::State> {
        self.settings.extensions()
    }

    #[cfg(feature = "selftest")]
    pub(crate) fn exports(&self) -> &Rc<ide_ui_export::State> {
        &self.editing.exports
    }

    pub(crate) fn terminals(&self) -> &Terminals {
        &self.terminals
    }

    pub(crate) fn lsp(&self) -> &ide_ui_lsp::LspState {
        &self.editing.lsp
    }

    pub(crate) fn agent(&self) -> &Rc<ide_ui_agent::State> {
        self.companion().agents()
    }

    pub(crate) fn git(&self) -> &Rc<ide_ui_git::State> {
        &self.editing.git
    }

    pub(crate) fn ci(&self) -> &Rc<ide_ui_ci::State> {
        &self.tool_panels.ci
    }

    pub(crate) fn debug(&self) -> &Rc<ide_ui_debug::State> {
        &self.debug
    }

    pub(crate) fn factory_ui(&self) -> &Rc<ide_ui_factory::State> {
        &self.factory_ui
    }

    pub(crate) fn debug_rotors(&self) -> &Rotors {
        &self.debug_rotors
    }

    pub(crate) fn browser(&self) -> &Rc<ide_ui_browser::State> {
        &self.browser
    }

    /// What the app keeps for the agents that use its tools.
    pub(crate) fn tool_server(&self) -> &ToolServer {
        &self.tool_server
    }

    pub(crate) fn secrets(&self) -> &Secrets {
        &self.access.secrets
    }

    pub(crate) fn leitstand(&self) -> &Leitstand {
        &self.leitstand.leitstand
    }

    /// The Leitstand's runtime, with where its orders run in servers instead.
    pub(crate) fn leitstand_runtime(&self) -> &Runtime {
        &self.leitstand
    }

    pub(crate) fn server(&self) -> &Link<AppContext<W>> {
        &self.access.server
    }

    pub(crate) fn server_wake(&self) -> &Wake {
        &self.access.server_wake
    }

    /// What the app keeps of the agent sessions servers run for its tabs.
    pub(crate) fn server_agents(&self) -> &Rc<ide_server_sessions::Agents> {
        &self.access.server_agents
    }

    /// The workspaces of this Mac's server, as the app read them last.
    pub(crate) fn server_workspaces(&self) -> &Lists {
        &self.access.server_workspaces
    }

    /// The agent and terminal tabs of this Mac's server as the windows show them.
    pub(crate) fn server_tabs(&self) -> &ServerTabs {
        &self.access.server_tabs
    }

    /// The overview of this Mac's server.
    pub(crate) fn central(&self) -> &CentralShown {
        &self.access.central
    }

    #[cfg(feature = "selftest")]
    pub(crate) fn mac_sources(&self) -> &crate::state::mac_sources::StandIn {
        &self.access.mac_sources
    }

    #[cfg(feature = "selftest")]
    pub(crate) fn mac_control(&self) -> &crate::state::mac_sources::StandIn {
        &self.access.mac_control
    }

    /// The questions to the disk whether the user trusts a folder.
    pub(crate) fn trust(&self) -> &ide_window_model::trust::Questions {
        &self.access.trust
    }

    /// The servers on other machines the user added.
    pub(crate) fn server_asks(&self) -> &Asks<AppContext<W>> {
        &self.access.server_asks
    }

    /// The sheet that picks a new workspace's folder on an added server.
    pub(crate) fn server_browsing(&self) -> &Browsing {
        &self.access.server_browsing
    }

    pub(crate) fn servers(&self) -> &ide_servers::added::Servers {
        &self.access.servers
    }

    /// The looks at what the user's iPhones lack at the servers this Mac is connected to.
    pub(crate) fn iphones(&self) -> &Looks {
        &self.records.iphones
    }

    pub(crate) fn feedback(&self) -> &house::Opened {
        &self.feedback
    }

    pub(crate) fn early_opens(&self) -> &EarlyOpens {
        &self.housekeeping.early_opens
    }

    /// The terminal command's calls that wait for the app.
    pub(crate) fn calls(&self) -> &Calls<(WindowId, TabId)> {
        &self.housekeeping.calls
    }

    pub(crate) fn memory(&self) -> &house::Memory {
        &self.housekeeping.memory
    }

    /// The updates that may wait while the user gives input.
    pub(crate) fn deferred(&self) -> &Deferred {
        &self.housekeeping.deferred
    }

    /// The main thread's heartbeat and the verbose log.
    pub(crate) fn health(&self) -> &Health {
        &self.housekeeping.health
    }

    pub(crate) fn remotes(&self) -> &ide_ui_remote::Remotes {
        &self.access.remotes
    }

    #[cfg(feature = "dictation")]
    pub(crate) fn dictation(&self) -> &Rc<ide_ui_dictation::State> {
        &self.editing.dictation
    }
}

/// The way back from other threads to the app context on the main thread: work carries it instead of looking the
/// context up when its answer arrives. The app context keeps one for as long as the app runs, so the last one never
/// drops on another thread.
pub(crate) struct Back<W: 'static>(Arc<MainThreadBound<Weak<AppContext<W>>>>);

impl<W: 'static> Clone for Back<W> {
    fn clone(&self) -> Back<W> {
        Back(Arc::clone(&self.0))
    }
}

impl<W: 'static> Back<W> {
    /// Runs `f` with the app context, on the main thread and while the app runs; the views reach the app this way
    /// without looking the context up.
    #[track_caller]
    pub(crate) fn with<R>(&self, f: impl FnOnce(&Rc<AppContext<W>>) -> R) -> Option<R> {
        let mtm = ide_core::main_thread::marker()?;
        let cx = self.0.get(mtm).upgrade()?;
        Some(f(&cx))
    }
}

#[cfg(test)]
impl<W: 'static> AppContext<W> {
    /// Gives a test's context [`Back::unbound`], so work that carries the way back starts and its answers go nowhere.
    pub(crate) fn unbind(&self)
    where
        W: 'static,
    {
        let _ = self.back.set(Back::unbound());
    }
}

#[cfg(test)]
impl<W: 'static> Back<W> {
    /// A way back that leads nowhere, for a test of what needs no context.
    pub(crate) fn unbound() -> Back<W> {
        // SAFETY: off the main thread `with` never gets at the value, and the clone below keeps it from being dropped.
        let mtm = unsafe { MainThreadMarker::new_unchecked() };
        let back = Back(Arc::new(MainThreadBound::new(Weak::new(), mtm)));
        let _: &Back<W> = Box::leak(Box::new(back.clone()));
        back
    }
}

/// The one store of the app's secrets — CI tokens and the own agent's keys — which they share.
pub(crate) struct Secrets {
    store: Arc<dyn SecretStore>,
    /// The same store for connections to other machines, which are made anew without the user asking.
    connections: Arc<dyn SecretStore>,
}

impl Default for Secrets {
    fn default() -> Self {
        if cfg!(feature = "selftest") && std::env::var_os("IDE_SELFTEST").is_some() {
            return Secrets::of(Arc::new(Memory::default()));
        }
        if let Some(store) = ide_secrets::debug_store() {
            return Secrets::of(store);
        }
        let service = objc2_foundation::NSBundle::mainBundle().bundleIdentifier().map_or_else(
            || ide_core::identity::identity().keychain_service().to_string(),
            |id| id.to_string(),
        );
        Secrets::of(Arc::new(Remembered::new(Keychain::new(&service))))
    }
}

impl Secrets {
    fn of(store: Arc<dyn SecretStore>) -> Secrets {
        let connections = Arc::new(Once::new(store.clone()));
        Secrets { store, connections }
    }

    pub(crate) fn store(&self) -> Arc<dyn SecretStore> {
        self.store.clone()
    }

    pub(crate) fn connections(&self) -> Arc<dyn SecretStore> {
        self.connections.clone()
    }
}
