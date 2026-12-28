//! Opening an agent tab: with a new session, with a past one, or for a session of the registry, made of its parts and
//! added to the window.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use ide_thread::Thread;
use ide_ui_common::workspace_host::{AsWorkspace, Workspace};
use objc2::rc::Retained;

use crate::source::{Resume, Source};
use crate::tab::OpensTabs;
use crate::tab::identity::Identity;
use crate::tab::place::Place;
use crate::tab::views::{self, Views};
use crate::timeline::TimelineOwner;
use crate::{Agent, AgentTab, State, agent_panel, agent_search, model};

/// Opens an agent tab with a new Claude session in the workspace's base path, or with the past session `resume`.
pub fn open_tab(
    state: &Rc<State>,
    controller: &(impl AsWorkspace + ?Sized),
    resume: Option<Resume>,
) -> Option<Rc<AgentTab>> {
    open_agent(state, controller, Agent::Claude, resume)
}

/// Opens an agent tab with a new session of `agent` in the workspace's base path, or with its past session `resume`;
/// a tab that shows `resume` already comes to the front instead.
pub fn open_agent(
    state: &Rc<State>,
    controller: &(impl AsWorkspace + ?Sized),
    agent: Agent,
    resume: Option<Resume>,
) -> Option<Rc<AgentTab>> {
    let controller = &controller.as_workspace();
    if let Some(resume) = &resume
        && let Some(open) = find_session_in(state, controller, &resume.session)
    {
        open.select();
        return Some(open);
    }
    open_new(controller, state, agent, resume, |tab| tab.launcher.start(tab))
}

/// Opens the agent tab of `agent`'s past session `resume` again as the workspace comes back: a Claude session shows
/// its conversation parked, its CLI starting once the tab comes to the front or gets a prompt.
pub fn restore_agent(
    state: &Rc<State>,
    controller: &(impl AsWorkspace + ?Sized),
    agent: Agent,
    resume: Resume,
) -> Option<Rc<AgentTab>> {
    open_new(&controller.as_workspace(), state, agent, Some(resume), |tab| {
        tab.parking.start_parked(tab)
    })
}

fn open_new(
    controller: &Workspace,
    state: &Rc<State>,
    agent: Agent,
    resume: Option<Resume>,
    start: fn(&AgentTab),
) -> Option<Rc<AgentTab>> {
    let tab = open(controller, state, agent, resume)?;
    started(controller, state, &tab, start);
    Some(tab)
}

/// Keeps `tab` among the agent tabs `state` holds, starts it with `start` and tells the workspace.
fn started(controller: &Workspace, state: &Rc<State>, tab: &Rc<AgentTab>, start: fn(&AgentTab)) {
    state.agent_tabs.tabs.borrow_mut().push(tab.clone());
    start(tab);
    agent_panel::changed(state, controller);
}

/// Opens an agent tab with the app's own agent, talking to `choice` or else to the model new threads start with.
#[cfg(feature = "own-agent")]
pub fn open_own(
    state: &Rc<State>,
    controller: &(impl AsWorkspace + ?Sized),
    choice: Option<crate::own_agent::ModelChoice>,
) -> Option<Rc<AgentTab>> {
    let controller = &controller.as_workspace();
    let tab = open(controller, state, Agent::Own, None)?;
    tab.state.borrow_mut().pick_own(choice);
    started(controller, state, &tab, |tab| tab.launcher.start(tab));
    Some(tab)
}

/// Opens an agent tab with a new session of `agent` that works in `cwd`, such as a thread's worktree, titled `title`.
pub fn open_agent_in(
    state: &Rc<State>,
    controller: &(impl AsWorkspace + ?Sized),
    agent: Agent,
    cwd: std::path::PathBuf,
    title: Option<&str>,
) -> Option<Rc<AgentTab>> {
    open_titled(&controller.as_workspace(), state, agent, cwd, title, |tab| {
        tab.launcher.start(tab)
    })
}

/// Opens an agent tab with a new session of `agent` in `cwd`, titled `title`, which `start` starts.
fn open_titled(
    controller: &Workspace,
    state: &Rc<State>,
    agent: Agent,
    cwd: PathBuf,
    title: Option<&str>,
    start: fn(&AgentTab),
) -> Option<Rc<AgentTab>> {
    let tab = open_in(controller, state, agent, cwd, None)?;
    if let Some(title) = title {
        tab.set_custom_title(state, title);
    }
    started(controller, state, &tab, start);
    Some(tab)
}

/// Opens an agent tab with the agent of the "+" menu's presets at `index`.
pub fn open_preset(state: &Rc<State>, controller: &(impl AsWorkspace + ?Sized), index: usize) -> Option<Rc<AgentTab>> {
    let (agent, _) = agent_search::preset_agents().into_iter().nth(index)?;
    open_agent(state, controller, agent, None)
}

/// The open tab of `controller`'s workspace that shows the agent session `session`.
fn find_session_in(state: &State, controller: &Workspace, session: &str) -> Option<Rc<AgentTab>> {
    state
        .agent_tabs
        .tabs
        .borrow()
        .iter()
        .find(|t| t.belongs_to(controller) && t.session_id().as_deref() == Some(session))
        .cloned()
}

/// A new tab in the workspace's base path running `agent`, not started yet; `state` holds the agent tabs.
fn open(controller: &Workspace, state: &Rc<State>, agent: Agent, resume: Option<Resume>) -> Option<Rc<AgentTab>> {
    let cwd = controller.project_root().or_else(|| controller.project())?;
    open_in(controller, state, agent, cwd, resume)
}

/// A new tab of the workspace running `agent` in `cwd`, not started yet.
fn open_in(
    controller: &Workspace,
    state: &Rc<State>,
    agent: Agent,
    cwd: PathBuf,
    resume: Option<Resume>,
) -> Option<Rc<AgentTab>> {
    let thread_id = resume.as_ref().and_then(|r| r.thread.clone()).unwrap_or_default();
    let thread = Thread::new(thread_id, agent.id(), &cwd);
    let tab = shared(build(controller, state, agent, cwd, thread, Source::Idle));
    let bookmarked = crate::agent_panel::is_bookmarked_in(state, tab.thread_id());
    tab.state.borrow_mut().opened(resume, bookmarked);
    crate::agent_panel::read_past(state, tab.cwd());
    add_to_window(&tab, state, controller);
    Some(tab)
}

/// A tab in `controller`'s window on `thread` of `agent` in `cwd`, whose session `source` runs; `agents` holds the
/// agent tabs and the app's session registry.
pub(crate) fn build(
    controller: &Workspace,
    agents: &Rc<State>,
    agent: Agent,
    cwd: PathBuf,
    thread: Thread,
    source: Source,
) -> AgentTab {
    let mtm = controller.mtm();
    let timelines: Weak<dyn ide_ui_agent_kit::Timelines> = Rc::downgrade(agents) as _;
    agents.kit.figures().show_in(timelines);
    // ACP agents take the user's last picks once their session runs.
    let choice = if matches!(agent, Agent::Claude) {
        crate::choices::of(agent.id())
    } else {
        crate::AgentChoice::default()
    };
    let (key, sessions) = agents.admit(crate::feed::wake(agents.back(mtm)));
    let identity = Identity::new(agents, agent, cwd, thread.id().clone());
    let thread = Arc::new(thread);
    let follows = matches!(source, Source::Driven(_));
    let target = crate::target::AgentTarget::new(mtm, key, agents);
    let outside = views::Outside {
        root: Retained::into_super(crate::root::AgentRoot::new(mtm, key, agents)),
        dictated: Rc::new(crate::dictated::TabComposer::new(agents, key)),
        target: Retained::into_super(Retained::into_super(target)),
    };
    let views = Views::new(controller, agents, outside, key, &identity, thread.clone(), follows);
    #[cfg(feature = "checkpoints")]
    let turn_bar = crate::turn_bar::TurnBar::new(mtm);
    #[cfg(feature = "checkpoints")]
    views.lay_out(mtm, Some(turn_bar.view()));
    #[cfg(not(feature = "checkpoints"))]
    views.lay_out(mtm, None);
    AgentTab {
        key,
        mtm,
        opener: Rc::new(Opener(Rc::downgrade(agents))),
        place: Place::new(*controller),
        views,
        #[cfg(feature = "checkpoints")]
        turn_bar,
        state: RefCell::new(model::State::new(identity.agent(), source, thread, choice)),
        identity,
        outbox: crate::parts::outbox::OutboxFile::default(),
        launcher: crate::parts::launcher::Launcher::new(sessions),
        parking: crate::parts::parking::Parking::default(),
        codex_remote: crate::parts::codex_remote::CodexRemote::default(),
        plan_plus: crate::parts::plan_plus::PlanPlus::default(),
        attention: crate::parts::attention::Attention::default(),
        menus: crate::parts::menus::Menus::default(),
        overlays: crate::dialog::Overlays::default(),
        outputs: crate::output_tab::Outputs::default(),
    }
}

/// How a tab opens others beside it.
struct Opener(Weak<State>);

impl OpensTabs for Opener {
    fn open(&self, workspace: &Workspace, agent: Agent, resume: Option<Resume>) -> Option<Rc<AgentTab>> {
        open_agent(&self.0.upgrade()?, workspace, agent, resume)
    }

    fn open_unstarted(
        &self,
        workspace: &Workspace,
        agent: Agent,
        cwd: PathBuf,
        title: Option<&str>,
    ) -> Option<Rc<AgentTab>> {
        open_titled(workspace, &self.0.upgrade()?, agent, cwd, title, |_| {})
    }

    fn open_over(&self, workspace: &Workspace, agent: Agent, resume: Option<Resume>) -> Option<Rc<AgentTab>> {
        open_new(workspace, &self.0.upgrade()?, agent, resume, |tab| {
            tab.launcher.start(tab)
        })
    }
}

/// `tab` shared, knowing itself.
pub(crate) fn shared(tab: AgentTab) -> Rc<AgentTab> {
    let tab = Rc::new(tab);
    tab.identity.is_of(&tab);
    let hooks: Weak<AgentTab> = Rc::downgrade(&tab);
    tab.views.composer().field.set_hooks(hooks);
    let owner: Weak<dyn TimelineOwner> = tab.identity.weak();
    tab.views.timeline().table.set_owner(owner.clone());
    #[cfg(feature = "checkpoints")]
    {
        let reviewed: Weak<dyn crate::turn_bar::TurnReviewed> = tab.identity.weak();
        tab.turn_bar.attach(reviewed);
    }
    let resized = Rc::downgrade(&tab);
    tab.views.follow_text_size(move || {
        if let Some(tab) = resized.upgrade() {
            tab.text_size_changed();
        }
    });
    tab.views.timeline().watch(owner);
    crate::parts::outbox::OutboxFile::restore(&tab);
    tab
}

/// Adds the tab to the window's tab bar and shows it as `state` has the app's part of it.
pub(crate) fn add_to_window(tab: &AgentTab, state: &Rc<State>, controller: &Workspace) {
    let agent = tab.identity.agent();
    tab.place.enter(controller, tab.tab_key(), agent, tab.root());
    tab.views.composer().set_agent(agent.name());
    tab.refresh_in(state);
}
