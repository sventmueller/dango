//! One agent tab: the parts it is made of and what holds between them. Each part keeps its fields to itself; what one
//! needs of the others the tab hands it.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;

use ide_session::Handle;
use ide_thread::{Status, Thread, ThreadId};
use ide_ui_common::workspace_host::{AgentStatus, Notices, TabId, Tabs, Workspace};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSView;

use super::AgentKey;
use super::acp::Agent;
use super::model::State;
use super::source::{Problem, Resume, Source};
use super::timeline::Timeline;
use identity::Identity;
use place::Place;
use views::Views;

mod identity;
mod news;
mod place;
mod queue;
mod root;
#[cfg(feature = "selftest")]
mod selftest_probe;
mod views;

pub(crate) use queue::listed;
#[cfg(feature = "selftest")]
pub use views::{INPUT_INSET, INPUT_WIDTH, SIDE_MARGIN};

/// An agent tab: one session with an agent, its timeline and its composer.
pub struct AgentTab {
    /// The tab's number, which the app's registry of agent tabs keeps it under.
    pub key: AgentKey,
    pub(super) mtm: MainThreadMarker,
    pub(super) identity: Identity,
    pub(super) place: Place,
    pub(super) views: Views,
    /// The bar that offers the review of the last turn's changes.
    #[cfg(feature = "checkpoints")]
    pub(super) turn_bar: crate::checkpoint::review::TurnBar,
    pub(super) state: RefCell<State>,
    /// The prompts that have not gone out for sure and the draft, as last handed to the disk.
    pub(super) outbox: super::compose::OutboxFile,
    pub(super) launcher: super::tab_session::Launcher,
    pub(super) parking: super::tab_parking::Parking,
    /// The action in progress while Codex Remote Control starts or moves its thread.
    pub(super) codex_remote: super::codex::remote::CodexRemote,
    pub(super) plan_plus: super::plan_plus::PlanPlus,
    pub(super) attention: super::attention::Attention,
    pub(super) menus: super::menus::Menus,
    pub(super) overlays: super::dialogs::Overlays,
    pub(super) outputs: super::output_tab::Outputs,
}

impl AgentTab {
    /// The state that holds the agent tabs, while the app runs.
    pub(crate) fn agents(&self) -> Option<Rc<crate::State>> {
        self.identity.agents().upgrade()
    }

    /// A new tab in the workspace's base path running `agent`, not started yet; `state` holds the agent tabs.
    pub(crate) fn open(
        controller: &Workspace,
        state: &Rc<crate::State>,
        agent: Agent,
        resume: Option<Resume>,
    ) -> Option<Rc<AgentTab>> {
        let cwd = controller.project_root().or_else(|| controller.project())?;
        AgentTab::open_in(controller, state, agent, cwd, resume)
    }

    /// A new tab of the workspace running `agent` in `cwd`, not started yet.
    pub(crate) fn open_in(
        controller: &Workspace,
        state: &Rc<crate::State>,
        agent: Agent,
        cwd: PathBuf,
        resume: Option<Resume>,
    ) -> Option<Rc<AgentTab>> {
        let thread_id = resume.as_ref().and_then(|r| r.thread.clone()).unwrap_or_default();
        let thread = Thread::new(thread_id, agent.id(), &cwd);
        let tab = AgentTab::shared(AgentTab::build(controller, state, agent, cwd, thread, Source::Idle));
        let bookmarked = crate::agent_panel::is_bookmarked_in(state, tab.thread_id());
        tab.state.borrow_mut().opened(resume, bookmarked);
        crate::agent_panel::read_past(state, tab.cwd());
        tab.add_to_window(state, controller);
        Some(tab)
    }

    /// A tab in `controller`'s window on `thread` of `agent` in `cwd`, whose session `source` runs; `agents` holds the
    /// agent tabs and the app's session registry.
    pub(super) fn build(
        controller: &Workspace,
        agents: &Rc<crate::State>,
        agent: Agent,
        cwd: PathBuf,
        thread: Thread,
        source: Source,
    ) -> AgentTab {
        let mtm = controller.mtm();
        // ACP agents take the user's last picks once their session runs.
        let choice = if matches!(agent, Agent::Claude) {
            super::choices::of(agent.id())
        } else {
            crate::AgentChoice::default()
        };
        let (key, sessions) = agents.admit();
        let identity = Identity::new(agents, agent, cwd, thread.id().clone());
        let thread = Arc::new(thread);
        let follows = matches!(source, Source::Driven(_));
        let views = Views::new(controller, agents, key, &identity, thread.clone(), follows);
        #[cfg(feature = "checkpoints")]
        let turn_bar = crate::checkpoint::review::TurnBar::new(mtm);
        #[cfg(feature = "checkpoints")]
        views.lay_out(mtm, Some(turn_bar.view()));
        #[cfg(not(feature = "checkpoints"))]
        views.lay_out(mtm, None);
        AgentTab {
            key,
            mtm,
            place: Place::new(*controller),
            views,
            #[cfg(feature = "checkpoints")]
            turn_bar,
            state: RefCell::new(State::new(identity.agent(), source, thread, choice)),
            identity,
            outbox: super::compose::OutboxFile::default(),
            launcher: super::tab_session::Launcher::new(sessions),
            parking: super::tab_parking::Parking::default(),
            codex_remote: super::codex::remote::CodexRemote::default(),
            plan_plus: super::plan_plus::PlanPlus::default(),
            attention: super::attention::Attention::default(),
            menus: super::menus::Menus::default(),
            overlays: super::dialogs::Overlays::default(),
            outputs: super::output_tab::Outputs::default(),
        }
    }

    /// `tab` shared, knowing itself.
    pub(super) fn shared(tab: AgentTab) -> Rc<AgentTab> {
        let tab = Rc::new(tab);
        tab.identity.is_of(&tab);
        let hooks: std::rc::Weak<AgentTab> = Rc::downgrade(&tab);
        tab.views.composer().field.set_hooks(hooks);
        tab.views.timeline().table.set_tab(Rc::downgrade(&tab));
        #[cfg(feature = "checkpoints")]
        tab.turn_bar.attach(Rc::downgrade(&tab));
        let resized = Rc::downgrade(&tab);
        tab.views.follow_text_size(move || {
            if let Some(tab) = resized.upgrade() {
                tab.text_size_changed();
            }
        });
        crate::timeline::Timeline::watch(&tab);
        super::compose::OutboxFile::restore(&tab);
        tab
    }

    /// Adds the tab to the window's tab bar and shows it as `state` has the app's part of it.
    pub(super) fn add_to_window(&self, state: &crate::State, controller: &Workspace) {
        let agent = self.identity.agent();
        self.place.enter(controller, self.tab_key(), agent, self.root());
        self.views.composer().set_agent(agent.name());
        self.refresh_in(state);
    }

    /// The key the window's document tabs know the tab by.
    pub fn tab_key(&self) -> String {
        format!("agent:{}", self.key.get())
    }

    /// The view the window shows as the tab.
    pub fn root(&self) -> Retained<NSView> {
        self.views.root()
    }

    /// The conversation's entries as the tab shows them.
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
    pub(crate) fn set_custom_title(&self, state: &crate::State, title: &str) {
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

    /// Whether the tab is the one showing in its window.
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

    /// Resumes presentation and live labels after a background tab comes back into view.
    pub(crate) fn show_pending(&self) {
        self.parking.seen();
        if self.attention.seen() {
            self.refresh_tab_mark();
        }
        self.conversation().show_pending();
        self.attention.start_ticking(self);
        self.parking.wake_deferred(self);
    }

    /// Shows the head, the timeline, the composer and the status line at the text size the user chose.
    pub(crate) fn text_size_changed(&self) {
        self.views.text_size_changed();
        self.refresh_chips();
        self.refresh_queue();
    }

    /// Has the window read again what it shows of the session, its tab's title and mark, where that changed.
    pub(super) fn activity_changed(&self) {
        let title = super::format::first_line(&self.title(), 32);
        self.place.activity_changed(title, self.agent_status());
    }

    /// Records the session in the thread index, which the past sessions read.
    pub(super) fn persist(&self) {
        let state = self.state.borrow();
        if state.thread().session().is_none() && state.thread().entries(&ide_thread::Lane::Main).is_empty() {
            return;
        }
        crate::agent_panel::record(
            ide_thread::IndexEntry::of(state.thread(), SystemTime::now()),
            state.thread().usage().subscription,
            state.custom_title().map(str::to_string),
        );
    }

    /// Takes in the bookmarks `state` read after the tab opened.
    pub(super) fn bookmarks_read(&self, state: &crate::State) {
        let on = crate::agent_panel::is_bookmarked_in(state, self.thread_id());
        self.state.borrow_mut().set_bookmarked(on);
        self.views.header().set_bookmarked(on);
    }

    pub(crate) fn set_problem(&self, problem: Option<Problem>) {
        self.state.borrow_mut().set_problem(problem);
        self.refresh();
    }

    /// Shows that the session did not start, for `problem`.
    pub(super) fn start_failed(&self, problem: Problem) {
        let replaced = self.state.borrow_mut().failed(problem);
        replaced.end();
        self.refresh();
    }

    /// Brings the head, the composer, the status line and the overlays up to date with the state.
    pub(crate) fn refresh(&self) {
        if let Some(cx) = self.agents() {
            self.refresh_in(&cx);
        }
    }

    /// `refresh` with the plan's usage and the context breakdown that `cx` keeps.
    pub(crate) fn refresh_in(&self, cx: &crate::State) {
        let (problem, thread, title) = {
            let state = self.state.borrow();
            (
                state.problem().cloned(),
                state.thread().clone(),
                state.title(&self.identity.untitled()),
            )
        };
        self.views.header().set_title(&title);
        self.views.header().set_bookmarked(self.state.borrow().bookmarked());
        self.refresh_remote();
        self.refresh_work();
        self.place.set_title(&super::format::first_line(&title, 32));
        if matches!(self.identity.agent(), Agent::Claude)
            && let Some(session) = self.session()
        {
            super::usage::fetch(cx, &session, &self.launcher.account());
        }
        self.views.status().show(cx, &thread, &self.launcher.account());
        self.refresh_composer();
        let shown = problem.as_ref().map(|problem| {
            let methods = self.state.borrow().acp_caps().map(|caps| caps.auth_methods.clone());
            (problem, methods.unwrap_or_default())
        });
        self.views.show_problem(
            shown.as_ref().map(|(problem, methods)| (*problem, &methods[..])),
            self.identity.agent().name(),
            super::tab_trust::wants_note(self, problem.as_ref()),
        );
        self.refresh_tab_mark();
    }

    pub(super) fn refresh_remote(&self) {
        use super::header::{Reach, Remote};

        if let Some(session) = self.codex_remote.session(self) {
            self.views
                .header()
                .set_remote(&self.codex_remote.shown(&session), Reach::Codex);
            return;
        }
        let remote = self.session().map(|s| s.remote_control()).unwrap_or_default();
        self.views.header().set_remote(&Remote::of(&remote), Reach::Claude);
    }

    pub(super) fn refresh_tab_mark(&self) {
        self.place.set_status(|| {
            if self.attention.wanted() && self.is_shown() && !crate::notify::user_looks_elsewhere(true) {
                self.attention.seen();
            }
            self.agent_status()
        });
    }

    /// What the tab and the workspace's row in the sidebar show: the session waits for the user, works, could not
    /// start or ended with an error, finished a turn while the user looked elsewhere, or rests.
    pub fn agent_status(&self) -> AgentStatus {
        crate::refresh::mark(&self.state.borrow(), self.attention.wanted())
    }

    /// Ends the session, as the tab closes, and lets go of the timeline's cards.
    pub(crate) fn close(&self) {
        self.persist();
        self.outbox.close(self);
        let source = self.state.borrow_mut().end();
        source.end();
        self.conversation().closed();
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

    /// Whether the keyboard focus is in the composer.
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
