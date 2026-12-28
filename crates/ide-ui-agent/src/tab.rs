//! One agent tab: the parts it is made of and what holds between them. Each part keeps its fields to itself; what one
//! needs of the others the tab hands it.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use ide_session::Handle;
use ide_thread::{Status, Thread, ThreadId};
use ide_ui_common::workspace_host::{AgentStatus, Notices, TabId, Tabs, Workspace};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSView;

use super::AgentKey;
use super::model;
use super::timeline::Timeline;
use crate::Agent;
use crate::parts;
use crate::source::Resume;
use crate::state::Kept;
use identity::Identity;
use place::Place;
use views::Views;

pub(crate) mod identity;
pub(crate) mod place;
mod queue;
#[cfg(feature = "selftest")]
mod selftest_probe;
pub(crate) mod views;

pub(crate) use queue::listed;
#[cfg(feature = "selftest")]
pub use views::SIDE_MARGIN;

/// The state of the agent tabs in the running app, what they show and the Agents panels, which the app keeps and
/// hands out through `StateHost::state`.
pub type State = crate::state::StateOf<AgentTab>;

/// Opens further agent tabs, for the commands and overlays of a tab that open one beside it.
pub(crate) trait OpensTabs {
    /// Opens a tab with a new session of `agent`, or with its past session `resume`, or brings the one on that to the
    /// front.
    fn open(&self, workspace: &Workspace, agent: Agent, resume: Option<Resume>) -> Option<Rc<AgentTab>>;
    /// Opens a tab titled `title` for a new session of `agent` in `cwd`, which its launcher starts only when asked.
    fn open_unstarted(
        &self,
        workspace: &Workspace,
        agent: Agent,
        cwd: PathBuf,
        title: Option<&str>,
    ) -> Option<Rc<AgentTab>>;
    /// Opens a tab in which `agent` goes on with `resume`, also while another tab still shows that session.
    fn open_over(&self, workspace: &Workspace, agent: Agent, resume: Option<Resume>) -> Option<Rc<AgentTab>>;
}

pub struct AgentTab {
    /// The tab's number, which the app's registry of agent tabs keeps it under.
    pub key: AgentKey,
    pub(super) mtm: MainThreadMarker,
    pub(super) identity: Identity,
    pub(crate) opener: Rc<dyn OpensTabs>,
    pub(super) place: Place,
    pub(super) views: Views,
    /// The bar that offers the review of the last turn's changes.
    #[cfg(feature = "checkpoints")]
    pub(super) turn_bar: crate::turn_bar::TurnBar,
    pub(super) state: RefCell<model::State>,
    /// The prompts that have not gone out for sure and the draft, as last handed to the disk.
    pub(super) outbox: parts::outbox::OutboxFile,
    pub(super) launcher: parts::launcher::Launcher,
    pub(super) parking: parts::parking::Parking,
    /// The action in progress while Codex Remote Control starts or moves its thread.
    pub(super) codex_remote: parts::codex_remote::CodexRemote,
    pub(super) plan_plus: parts::plan_plus::PlanPlus,
    pub(super) attention: parts::attention::Attention,
    pub(super) menus: parts::menus::Menus,
    pub(super) overlays: crate::dialog::Overlays<AgentTab>,
    pub(super) outputs: super::output_tab::Outputs,
}

impl AgentTab {
    /// The state that holds the agent tabs, while the app runs.
    pub(crate) fn agents(&self) -> Option<Rc<State>> {
        self.identity.agents().upgrade()
    }

    /// The key the window's document tabs know the tab by.
    pub fn tab_key(&self) -> String {
        format!("agent:{}", self.key.get())
    }

    pub fn root(&self) -> Retained<NSView> {
        self.views.root()
    }

    pub(crate) fn conversation(&self) -> &Timeline {
        self.views.timeline()
    }

    pub(crate) fn controller(&self) -> Option<Workspace> {
        self.place.open_workspace()
    }

    pub(crate) fn belongs_to(&self, controller: &Workspace) -> bool {
        self.place.is_in(controller)
    }

    /// The agent's id for the conversation, once it has one, which the restored state keeps (`KeptSession`).
    pub fn session_id(&self) -> Option<String> {
        let state = self.state.borrow();
        state
            .thread()
            .session()
            .map(str::to_string)
            .or_else(|| state.resume().map(|r| r.session.clone()))
    }

    /// The thread the session belongs to in the agents panel.
    pub fn thread_id(&self) -> &ThreadId {
        self.identity.thread()
    }

    /// The folder the session works in: the workspace's base path.
    pub fn cwd(&self) -> &Path {
        self.identity.cwd()
    }

    /// Names the thread `title`, as the user would rename it, and shows it as `state` has the app's part of it.
    pub(crate) fn set_custom_title(&self, state: &Rc<State>, title: &str) {
        self.state.borrow_mut().set_custom_title(title.to_string());
        self.refresh_in(state);
    }

    /// The title the tab and the session list show.
    pub fn title(&self) -> String {
        self.state.borrow().title(&self.identity.untitled())
    }

    pub fn snapshot(&self) -> Thread {
        self.state.borrow().thread().as_ref().clone()
    }

    /// The last state received by the UI, shared without copying its history.
    pub fn view_snapshot(&self) -> Arc<Thread> {
        self.state.borrow().thread().clone()
    }

    /// Why the session could not start or ended, in the user's words.
    pub fn problem_words(&self) -> Option<String> {
        self.state.borrow().problem().and_then(|p| p.words()).map(str::to_owned)
    }

    /// The window tab that shows it, once it has one.
    pub fn tab(&self) -> Option<TabId> {
        self.place.tab()
    }

    /// The running Claude session, if there is one.
    pub(crate) fn session(&self) -> Option<Handle> {
        self.state.borrow().source().session().filter(|s| !s.is_ended())
    }

    /// What the session is doing, as the tab's symbol and the agents panel show it.
    pub fn status(&self) -> Status {
        self.state.borrow().status()
    }

    pub(crate) fn is_shown(&self) -> bool {
        self.views.is_shown()
    }

    /// Brings the tab and its window to the front.
    pub fn select(&self) {
        if let Some(controller) = self.controller() {
            controller.select_tab(&self.tab_key());
            if let Some(window) = controller.window() {
                window.makeKeyAndOrderFront(None);
            }
        }
    }

    /// What the tab and the workspace's row in the sidebar show: the session waits for the user, works, could not
    /// start or ended with an error, finished a turn while the user looked elsewhere, or rests.
    pub fn agent_status(&self) -> AgentStatus {
        crate::refresh::mark(&self.state.borrow(), self.attention.wanted())
    }

    /// Stops the current turn, as `by` asked; background work goes on. The window's foot says what stopped it.
    pub fn stop_turn(&self, by: super::Stop) {
        if !self.state.borrow().busy() {
            return;
        }
        ide_core::diag::report("stopping a turn", format!("{by:?}"));
        super::stop::record(by, self.identity.agent().id(), self.thread_id().as_str());
        self.place.workspace().show_notice(by.notice());
        self.state.borrow().source().interrupt();
    }

    pub fn composer_has_focus(&self) -> bool {
        self.views.composer().has_focus()
    }

    /// Puts `text` into the composer for the user to read and send, and moves the keyboard focus there.
    pub fn set_draft(&self, text: &str) {
        self.views.composer().set_text(text);
        self.focus_composer();
    }

    /// Adds text from outside to the next message, such as a CI log.
    pub fn attach_outside(&self, attachment: ide_thread::Attachment) {
        self.views.composer().field.push([attachment]);
        self.refresh_chips();
    }

    /// Moves the keyboard focus to the composer, remembering where it was.
    pub fn focus_composer(&self) {
        self.views.take_focus();
    }

    /// Gives the keyboard focus back to where it was before ⌘Esc moved it into the composer.
    pub(crate) fn leave_focus(&self) {
        self.views.give_back_focus();
    }
}

/// Whether work of `thread` runs on beside its turn: a subagent, a workflow or a background command, but not the
/// agent's own housekeeping.
pub(crate) fn delegates(thread: &Thread) -> bool {
    ide_agent_host::finish::delegates(thread)
}

impl Kept for AgentTab {
    fn key(&self) -> AgentKey {
        self.key
    }

    fn belongs_to(&self, workspace: &Workspace) -> bool {
        AgentTab::belongs_to(self, workspace)
    }
}
