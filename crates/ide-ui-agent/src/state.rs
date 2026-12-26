//! What the app keeps for the agent tabs: the open tabs, the registry their sessions run in, and what they share. It
//! knows of a tab only what [`Kept`] says, so that everything a tab is made of can stand on it.

use std::cell::RefCell;
#[cfg(feature = "checkpoints")]
use std::collections::HashMap;
#[cfg(feature = "checkpoints")]
use std::path::PathBuf;
use std::rc::Rc;

use ide_session::SessionId;
use ide_ui_common::back::{Back, Home};
use ide_ui_common::registry::Serial;
use ide_ui_common::workspace_host::Workspace;
use objc2::MainThreadMarker;

use crate::driven::Sessions;
use crate::{AgentKey, context_view, offered, page_selections, panel, plan_docs, registry, usage};

/// A tab as the state finds it.
pub trait Kept {
    fn key(&self) -> AgentKey;
    fn belongs_to(&self, workspace: &Workspace) -> bool;
}

/// Every open agent tab, in the order they were opened; a tab leaves when it is closed.
pub(crate) struct AgentTabs<T> {
    pub(crate) tabs: RefCell<Vec<Rc<T>>>,
    pub(crate) keys: Serial,
}

/// The state of the agent tabs in the running app, what they show and the Agents panels, which the app keeps and
/// hands out through `StateHost::state`.
pub struct StateOf<T: 'static> {
    home: Home<StateOf<T>>,
    /// The activity view, which lists the work of a tab and, from the app's toolbar, everything that runs.
    activity: Rc<ide_ui_activity::State>,
    pub(crate) agent_panels: panel::AgentPanels,
    pub(crate) agent_tabs: AgentTabs<T>,
    pub(crate) plan: plan_docs::PlanState,
    /// The kit's state, which the cards and the compose fields are given.
    pub(crate) kit: Rc<ide_ui_agent_kit::State>,
    pub(crate) context_gauges: context_view::ContextGauges,
    pub(crate) page_selections: page_selections::PageSelections,
    pub(crate) usage: usage::Usage,
    #[cfg(feature = "selftest")]
    pub(crate) rewind_alerts: crate::rewind_actions::selftest_probe::RewindAlerts,
    /// The app's registry, where the agent tabs run their sessions, once the app handed it over.
    pub(crate) sessions: RefCell<Option<Rc<dyn Sessions>>>,
    /// The registry the crate keeps where the app hands over none, made as the first tab opens.
    pub(crate) local: RefCell<Option<Rc<registry::Local>>>,
    /// What `agents` found for each base path, until `agents_changed`.
    pub(crate) offered: offered::Offered,
    /// The checkpoints of each folder a tab works in.
    #[cfg(feature = "checkpoints")]
    pub(crate) checkpoints: RefCell<HashMap<PathBuf, ide_agent_host::checkpoints::Store>>,
}

impl<T> Default for StateOf<T> {
    fn default() -> StateOf<T> {
        StateOf {
            home: Default::default(),
            activity: Default::default(),
            agent_panels: Default::default(),
            agent_tabs: AgentTabs {
                tabs: RefCell::default(),
                keys: Serial::default(),
            },
            plan: Default::default(),
            kit: Default::default(),
            context_gauges: Default::default(),
            page_selections: Default::default(),
            usage: Default::default(),
            #[cfg(feature = "selftest")]
            rewind_alerts: Default::default(),
            sessions: Default::default(),
            local: Default::default(),
            offered: Default::default(),
            #[cfg(feature = "checkpoints")]
            checkpoints: Default::default(),
        }
    }
}

impl<T: Kept> StateOf<T> {
    /// The way back to `self` for work on another thread.
    pub(crate) fn back(self: &Rc<Self>, mtm: MainThreadMarker) -> Back<StateOf<T>> {
        self.home.back(self, mtm)
    }

    /// The activity view the tabs' lists open in, which the app's toolbar opens too.
    pub fn activity(&self) -> &Rc<ide_ui_activity::State> {
        &self.activity
    }

    /// The kit's state, which a compose field outside an agent tab needs too.
    pub fn kit(&self) -> Rc<ide_ui_agent_kit::State> {
        Rc::clone(&self.kit)
    }

    /// Makes `sessions` the registry the agent tabs opened from now on start their sessions in; once, as the app
    /// starts. Without it the crate keeps a registry of its own.
    pub fn install_sessions(&self, sessions: Rc<dyn Sessions>) {
        *self.sessions.borrow_mut() = Some(sessions);
    }

    /// The key of an agent tab that opens now, which no tab had before, and the registry it starts its session in; the
    /// crate's own, made where the app gave none, tells `wake` which session reported something.
    pub(crate) fn admit(
        &self,
        wake: impl Fn(SessionId) + Send + Sync + 'static,
    ) -> (AgentKey, Option<Rc<dyn Sessions>>) {
        let sessions = self.sessions.borrow().clone().unwrap_or_else(|| {
            let local: Rc<dyn Sessions> = self
                .local
                .borrow_mut()
                .get_or_insert_with(|| registry::Local::new(wake))
                .clone();
            local
        });
        (AgentKey::new(self.agent_tabs.keys.next()), Some(sessions))
    }

    /// The registry the crate keeps, once a tab made it.
    pub(crate) fn registry(&self) -> Option<Rc<registry::Local>> {
        self.local.borrow().clone()
    }

    pub(crate) fn tab(&self, key: AgentKey) -> Option<Rc<T>> {
        self.agent_tabs.tabs.borrow().iter().find(|t| t.key() == key).cloned()
    }

    /// Every open agent tab, in the order they were opened.
    pub(crate) fn tabs(&self) -> Vec<Rc<T>> {
        self.agent_tabs.tabs.borrow().clone()
    }

    /// The open agent tabs of `controller`'s workspace.
    pub(crate) fn tabs_of(&self, controller: &Workspace) -> Vec<Rc<T>> {
        self.tabs().into_iter().filter(|t| t.belongs_to(controller)).collect()
    }
}
