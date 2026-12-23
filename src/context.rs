//! The app context (E97): the open objects, the work that runs and the app's state, which the app delegate creates and
//! hands to the window controllers by `Rc`. xtask/thread-locals.md lists what stays outside it and why.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use ide_agent::{Keychain, Memory, Remembered, SecretStore};
use ide_secrets::Once;

use objc2::MainThreadMarker;
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2_app_kit::NSApplication;

use crate::app::AppDelegate;
use crate::editor::EditorTextView;
use crate::window::WindowController;

/// The file lists and the documents as they read.
#[derive(Default)]
struct FileViews {
    files: Rc<ide_ui_files::State>,
    previews: Rc<ide_ui_preview::State>,
}

/// Where the app writes down what its windows show: for the next launch, and for the iPhone.
#[derive(Default)]
struct Records {
    session: crate::session::Saving,
    companion: Rc<ide_ui_companion::State>,
    iphones: crate::companion::grant::Looks,
}

/// The stored secrets and the machines of the remote workspaces, which sign in with them.
#[derive(Default)]
struct Access {
    secrets: Secrets,
    remotes: ide_ui_remote::Remotes,
    server: crate::server_link::Link,
    server_agents: Rc<crate::server_agents::Agents>,
    server_wake: crate::server_agents::Wake,
    server_workspaces: crate::server_workspaces::Lists,
    server_asks: crate::server_workspaces::Asks,
    server_tabs: crate::server_tabs::ServerTabs,
    servers: crate::servers::Servers,
    server_browsing: crate::servers::Browsing,
    trust: crate::trust::Questions,
}

/// What the app keeps beside its windows: the files asked to open before launch ended, the watch on its memory, the
/// updates that wait for input to go first and the main thread's heartbeat with the verbose log (E355).
#[derive(Default)]
struct Housekeeping {
    early_opens: crate::app::EarlyOpens,
    memory: crate::memory::Memory,
    deferred: crate::defer::Deferred,
    health: crate::health::Health,
}

/// The panels of a folder's tests, problems, containers and CI runs, with the CI's log tabs, and the tasks it runs.
#[derive(Default)]
struct ToolPanels {
    tasks: crate::tasks::Tasks,
    tests: Rc<ide_ui_tests::State>,
    containers: Rc<ide_ui_containers::State>,
    ci: Rc<ide_ui_ci::State>,
    problems: crate::problems::ProblemsPanels,
}

/// What follows the app's data folder: the settings sync and the watcher that reports outside changes.
#[derive(Default)]
struct DataFolder {
    settings_sync: crate::settings_sync::SettingsSync,
    data_watch: crate::data_watch::DataWatch,
}

/// The app's open objects, running work and state.
#[derive(Default)]
pub(crate) struct AppContext {
    windows: Registry<Retained<WindowController>>,
    workspaces: crate::window::workspaces::Groups,
    records: Records,
    navigation: crate::navigation::Navigation,
    new_tab_menu: crate::window::NewTabMenu,
    agent_choices: crate::window::AgentChoicesCache,
    activity: Rc<ide_ui_activity::State>,
    settings: Rc<ide_ui_settings::State>,
    /// The user's shortcuts as the menus were built with them.
    keymap: RefCell<ide_keymap::Keymap>,
    /// The editors of every window, with what they share.
    editor: Rc<ide_ui_editor::State>,
    file_views: FileViews,
    site_previews: crate::site_preview::SitePreviews,
    data_folder: DataFolder,
    tool_panels: ToolPanels,
    exports: Rc<ide_ui_export::State>,
    search_panels: crate::window::SearchPanels,
    hierarchy_panels: crate::window::HierarchyPanels,
    terminals: crate::terminal::Terminals,
    lsp: Rc<ide_ui_lsp::LspState>,
    agent: Rc<ide_ui_agent::State>,
    git: Rc<ide_ui_git::State>,
    debug: Rc<ide_ui_debug::State>,
    factory_ui: Rc<ide_ui_factory::State>,
    debug_rotors: crate::debug::Rotors,
    browser: Rc<ide_ui_browser::State>,
    access: Access,
    leitstand: crate::leitstand::Runtime,
    feedback: crate::feedback::Opened,
    housekeeping: Housekeeping,
    #[cfg(feature = "dictation")]
    dictation: Rc<ide_ui_dictation::State>,
}

impl AppContext {
    /// The context of the running app, for code that reaches the main thread without one at hand, such as an answer
    /// from a worker thread, which carries only ids (Review C11).
    #[expect(
        clippy::expect_used,
        reason = "the app delegate exists from launch on, before anything asks for the app context"
    )]
    pub(crate) fn get(mtm: MainThreadMarker) -> Rc<AppContext> {
        Self::of_delegate(mtm).expect("the app delegate exists before anything asks for the app context")
    }

    fn of_delegate(mtm: MainThreadMarker) -> Option<Rc<AppContext>> {
        let delegate = NSApplication::sharedApplication(mtm).delegate()?;
        let object: &AnyObject = delegate.as_ref();
        Some(object.downcast_ref::<AppDelegate>()?.context())
    }
    pub(crate) fn windows(&self) -> &Registry<Retained<WindowController>> {
        &self.windows
    }

    pub(crate) fn workspaces(&self) -> &crate::window::workspaces::Groups {
        &self.workspaces
    }

    pub(crate) fn session(&self) -> &crate::session::Saving {
        &self.records.session
    }

    pub(crate) fn companion(&self) -> &Rc<ide_ui_companion::State> {
        &self.records.companion
    }

    pub(crate) fn navigation(&self) -> &crate::navigation::Navigation {
        &self.navigation
    }

    pub(crate) fn tasks(&self) -> &crate::tasks::Tasks {
        &self.tool_panels.tasks
    }

    pub(crate) fn new_tab_menu(&self) -> &crate::window::NewTabMenu {
        &self.new_tab_menu
    }

    pub(crate) fn agent_choices(&self) -> &crate::window::AgentChoicesCache {
        &self.agent_choices
    }

    pub(crate) fn activity(&self) -> &Rc<ide_ui_activity::State> {
        &self.activity
    }

    pub(crate) fn settings(&self) -> &Rc<ide_ui_settings::State> {
        &self.settings
    }

    pub(crate) fn keymap(&self) -> &RefCell<ide_keymap::Keymap> {
        &self.keymap
    }

    pub(crate) fn editors(&self) -> &Registry<Weak<EditorTextView>> {
        self.editor.editors()
    }

    pub(crate) fn editor(&self) -> &Rc<ide_ui_editor::State> {
        &self.editor
    }

    pub(crate) fn previews(&self) -> &Rc<ide_ui_preview::State> {
        &self.file_views.previews
    }

    pub(crate) fn files(&self) -> &Rc<ide_ui_files::State> {
        &self.file_views.files
    }

    pub(crate) fn site_previews(&self) -> &crate::site_preview::SitePreviews {
        &self.site_previews
    }

    pub(crate) fn settings_sync(&self) -> &crate::settings_sync::SettingsSync {
        &self.data_folder.settings_sync
    }

    pub(crate) fn data_watch(&self) -> &crate::data_watch::DataWatch {
        &self.data_folder.data_watch
    }

    pub(crate) fn tests(&self) -> &Rc<ide_ui_tests::State> {
        &self.tool_panels.tests
    }

    pub(crate) fn problems(&self) -> &crate::problems::ProblemsPanels {
        &self.tool_panels.problems
    }

    pub(crate) fn containers(&self) -> &Rc<ide_ui_containers::State> {
        &self.tool_panels.containers
    }

    pub(crate) fn exports(&self) -> &Rc<ide_ui_export::State> {
        &self.exports
    }

    pub(crate) fn search_panels(&self) -> &crate::window::SearchPanels {
        &self.search_panels
    }

    pub(crate) fn hierarchy_panels(&self) -> &crate::window::HierarchyPanels {
        &self.hierarchy_panels
    }

    pub(crate) fn terminals(&self) -> &crate::terminal::Terminals {
        &self.terminals
    }

    pub(crate) fn lsp(&self) -> &Rc<ide_ui_lsp::LspState> {
        &self.lsp
    }

    pub(crate) fn agent(&self) -> &Rc<ide_ui_agent::State> {
        &self.agent
    }

    pub(crate) fn git(&self) -> &Rc<ide_ui_git::State> {
        &self.git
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

    pub(crate) fn debug_rotors(&self) -> &crate::debug::Rotors {
        &self.debug_rotors
    }

    pub(crate) fn browser(&self) -> &Rc<ide_ui_browser::State> {
        &self.browser
    }

    pub(crate) fn secrets(&self) -> &Secrets {
        &self.access.secrets
    }

    pub(crate) fn leitstand(&self) -> &crate::leitstand::Leitstand {
        self.leitstand.leitstand()
    }

    /// The Leitstand's runtime with the way back to this context, for binding them as the app starts.
    pub(crate) fn leitstand_runtime(&self) -> &crate::leitstand::Runtime {
        &self.leitstand
    }

    pub(crate) fn server(&self) -> &crate::server_link::Link {
        &self.access.server
    }

    pub(crate) fn server_wake(&self) -> &crate::server_agents::Wake {
        &self.access.server_wake
    }

    /// What the app keeps of the agent sessions servers run for its tabs (E425, E426, E430).
    pub(crate) fn server_agents(&self) -> &Rc<crate::server_agents::Agents> {
        &self.access.server_agents
    }

    /// The workspaces of this Mac's server, as the app read them last (E378).
    pub(crate) fn server_workspaces(&self) -> &crate::server_workspaces::Lists {
        &self.access.server_workspaces
    }

    /// The agent and terminal tabs of this Mac's server as the windows show them (docs/phase-30.md, E439).
    pub(crate) fn server_tabs(&self) -> &crate::server_tabs::ServerTabs {
        &self.access.server_tabs
    }

    /// The questions to the disk whether the user trusts a folder (E22).
    pub(crate) fn trust(&self) -> &crate::trust::Questions {
        &self.access.trust
    }

    /// The servers on other machines the user added (E385).
    pub(crate) fn server_asks(&self) -> &crate::server_workspaces::Asks {
        &self.access.server_asks
    }

    /// The sheet that picks a new workspace's folder on an added server.
    pub(crate) fn server_browsing(&self) -> &crate::servers::Browsing {
        &self.access.server_browsing
    }

    pub(crate) fn servers(&self) -> &crate::servers::Servers {
        &self.access.servers
    }

    /// The looks at what the user's iPhones lack at the servers this Mac is connected to (E304).
    pub(crate) fn iphones(&self) -> &crate::companion::grant::Looks {
        &self.records.iphones
    }

    /// The way back to this context for work that starts now (E143).
    pub(crate) fn back(&self) -> crate::leitstand::Back {
        self.leitstand.back()
    }

    pub(crate) fn feedback(&self) -> &crate::feedback::Opened {
        &self.feedback
    }

    pub(crate) fn early_opens(&self) -> &crate::app::EarlyOpens {
        &self.housekeeping.early_opens
    }

    pub(crate) fn memory(&self) -> &crate::memory::Memory {
        &self.housekeeping.memory
    }

    /// The updates that may wait while the user gives input (E331).
    pub(crate) fn deferred(&self) -> &crate::defer::Deferred {
        &self.housekeeping.deferred
    }

    /// The main thread's heartbeat and the verbose log (E355).
    pub(crate) fn health(&self) -> &crate::health::Health {
        &self.housekeeping.health
    }

    pub(crate) fn remotes(&self) -> &ide_ui_remote::Remotes {
        &self.access.remotes
    }

    #[cfg(feature = "dictation")]
    pub(crate) fn dictation(&self) -> &Rc<ide_ui_dictation::State> {
        &self.dictation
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

/// `AppContext::get` from code that runs on the main thread but holds no marker for it.
#[expect(
    clippy::expect_used,
    reason = "callers run on the main thread, where the app context lives"
)]
pub(crate) fn app() -> Rc<AppContext> {
    AppContext::get(MainThreadMarker::new().expect("the app context lives on the main thread"))
}

/// The app context unless the app has none (yet), for code such as `Drop` that must not fail.
pub(crate) fn try_app() -> Option<Rc<AppContext>> {
    AppContext::of_delegate(MainThreadMarker::new()?)
}

pub(crate) use ide_ui_common::registry::Registry;
