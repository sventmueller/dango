//! What the app keeps for the settings window. It knows of the window only what [`Shown`] says, so that the host and
//! every page can stand on it.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use ide_core::reading::Reading;
use ide_mcp::harness::Standing;
use objc2::rc::Retained;
use objc2_app_kit::{NSPanel, NSWindow};

/// Where the page of the look sits in the sidebar.
pub(crate) const LOOK_TAB: isize = 1;
/// Where the page of extensions sits in the sidebar.
pub(crate) const EXTENSIONS_TAB: isize = 2;
/// Where the page of connectors sits in the sidebar.
pub(crate) const CONNECTORS_TAB: isize = 3;
/// Where the Server page sits in the sidebar.
pub(crate) const SERVER_TAB: isize = 4;
/// Where the page of the central workspace sits in the sidebar.
pub(crate) const CENTRAL_TAB: isize = 5;
/// Where the page of the Mac's sources sits in the sidebar.
pub(crate) const MAC_SOURCES_TAB: isize = 6;
/// Where the page of the use of the Mac sits in the sidebar.
pub(crate) const MAC_CONTROL_TAB: isize = 7;
/// Where the Editor page sits in the sidebar.
#[cfg(feature = "selftest")]
pub(crate) const EDITOR_TAB: isize = 8;
/// Where the Terminal page sits in the sidebar.
#[cfg(feature = "selftest")]
pub(crate) const TERMINAL_TAB: isize = 9;
/// Where the Shortcuts page sits in the sidebar.
#[cfg(feature = "selftest")]
pub(crate) const SHORTCUTS_TAB: isize = 10;
/// Where the CI page sits in the sidebar.
pub(crate) const CI_TAB: isize = 11;
/// Where the Agents page sits in the sidebar.
pub(crate) const AGENTS_TAB: isize = 12;
/// Where the own agent's page sits in the sidebar.
pub(crate) const AGENT_TAB: isize = 14;
/// Where the languages' page sits in the sidebar.
pub(crate) const LANGUAGES_TAB: isize = 15;
/// Where the dictation page sits in the sidebar.
#[cfg(all(feature = "dictation", feature = "selftest"))]
pub(crate) const DICTATION_TAB: isize = 16;
/// Where the page of edit prediction sits in the sidebar: the last.
pub(crate) const PREDICTION_TAB: isize = if cfg!(feature = "dictation") { 17 } else { 16 };

/// What changed, so the pages that show it read it again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Changed {
    /// Every page, as after a change did not reach the disk.
    Everything,
    /// The settings of the General, Editor, Terminal and Shortcuts tabs and which agents new tabs offer.
    General,
    Agents,
    /// Who gets the app's tools, or how an agent outside the app stands to them.
    AppTools,
    Ci,
    Prediction,
    /// An installation of a language's tool.
    Tools,
}

/// The settings window as the state keeps it once it was built.
pub(crate) trait Shown {
    fn window(&self) -> &NSWindow;
    /// Brings the window to the front, its pages showing what the settings hold now.
    fn show(&self, state: &State);
    /// Shows the page at `index` of the sidebar.
    fn select(&self, index: isize);
    /// Shows the connectors of `server`, none for this Mac's.
    fn show_connectors(&self, server: Option<&str>);
    /// Turns to the models on that page.
    fn show_models(&self, server: Option<&str>);
    /// Shows on the pages `changed` names what the settings hold now.
    fn reload(&self, state: &State, changed: Changed);
    /// Takes in what a look at the tools of every built-in language found.
    fn tools_found(&self, rows: Vec<ide_lsp::Row>);
    /// Takes in whether the keychain holds a license key for PHP's server, or why that is not known.
    fn license_key_told(&self, answer: Result<bool, ide_core::explain::Explained>);
    /// The window with its pages, for the self-test.
    #[cfg(feature = "selftest")]
    fn built(&self) -> &crate::window::SettingsWindow;
}

/// The window with what a server on another machine keeps.
pub(crate) trait KeptShown {
    fn server(&self) -> &str;
    /// Brings the window to the front and reads the server's lists anew.
    fn show(&self);
    /// The window with its rows, for the self-test.
    #[cfg(feature = "selftest")]
    fn built(&self) -> &crate::kept::KeptWindow;
}

/// The settings window and what its pages keep beyond their views.
#[derive(Default)]
pub struct State {
    extensions: Rc<ide_ui_extensions::State>,
    pub(crate) shown: RefCell<Option<Rc<dyn Shown>>>,
    pub(crate) agent_registry: AgentRegistryWindow,
    outside_agents: OutsideAgents,
    /// The windows of the servers on other machines, each kept once it was opened.
    pub(crate) kept: RefCell<Vec<Rc<dyn KeptShown>>>,
}

impl State {
    /// What the app keeps of extensions, which two of the pages show.
    pub fn extensions(&self) -> &Rc<ide_ui_extensions::State> {
        &self.extensions
    }

    /// How the agents outside the app stand to its tools.
    pub fn outside_agents(&self) -> &OutsideAgents {
        &self.outside_agents
    }

    /// The settings window, if it was opened.
    pub(crate) fn shown(&self) -> Option<Rc<dyn Shown>> {
        self.shown.borrow().clone()
    }

    /// The window of `server`, if it was opened.
    pub(crate) fn kept_of(&self, server: &str) -> Option<Rc<dyn KeptShown>> {
        self.kept.borrow().iter().find(|kept| kept.server() == server).cloned()
    }

    /// Brings the open settings window to the front with the page at `index`.
    pub(crate) fn show_page(&self, index: isize) {
        if let Some(shown) = self.shown() {
            shown.show(self);
            shown.select(index);
        }
    }
}

/// The agents outside the app as the app found them last, and the work that looks at them.
#[derive(Default)]
pub struct OutsideAgents {
    /// How each stands to the app's tools, by its id; empty before the first look.
    pub standings: RefCell<BTreeMap<&'static str, Standing>>,
    pub looking: RefCell<Reading<()>>,
    /// Whether the question whether they get the tools is planned or shows.
    pub asking: Cell<bool>,
}

/// The agent registry window, what its installations have got to and what it lists.
#[derive(Default)]
pub(crate) struct AgentRegistryWindow {
    /// What each installation running now has got to, by the agent's id; the registry's fetch under the empty id.
    pub(crate) progress: RefCell<HashMap<String, String>>,
    /// The registry window, kept while the app runs.
    pub(crate) window: RefCell<Option<Retained<NSPanel>>>,
    /// The registry's ids in the window's order, which its buttons' tags count.
    pub(crate) shown: RefCell<Vec<String>>,
}
