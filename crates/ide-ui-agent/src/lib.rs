//! The agent tab: one Claude, Codex, OpenCode or ACP session per tab in the base path of its workspace, with its
//! timeline, composer and status, as the official Claude Code extension shows it, drawn natively; Dango's Agents
//! panel, and behind the feature `own-agent` Dango's own agent (E6). The crate knows a workspace only by its id
//! (`ide_ui_common::workspace_host::Workspace`) and reaches the app's terminals, editors, the files of the base path,
//! trust and notifications through its `Host`.
//!
//! Every tab runs its session in an `ide_session::Registry`: the app's, which [`State::install_sessions`] hands over
//! as the app starts, else one the crate keeps, which starts its processes through
//! `ide_process::Supervisor::global()` and flushes on the main thread through `main_soon`. The self-test plays
//! recordings there through `ide_session::stand_in::replay_path` instead. [`attach`] opens a tab on a session of the
//! registry it did not start, such as a work order's (E184); the app feeds those tabs with [`session_fed`] after each
//! flush. [`plan::spec_view`] shows a specification without a session (E178).
//!
//! # Opening
//!
//! [`open_agent`] opens a tab with a new session of an [`Agent`] in the base path of a workspace, or with the past
//! session a [`Resume`] names; [`agents`] lists what the "new agent" menu offers. [`restore`] opens the tab of a
//! [`KeptSession`] again as a workspace comes back, its conversation parked until the tab comes to the front.
//!
//! # Status
//!
//! Each tab shows its [`AgentStatus`] on its tab and in the workspace's row of the sidebar through
//! `TabDecor::set_tab_status`; [`AgentTab::agent_status`] reads it, [`running`] names the tabs that work, as quitting asks.
//! A turn that ends while the user looks elsewhere posts a notification through `SessionEventsHost::post_notice` and
//! shows `Attention` until the tab comes to the front.

mod acp;
mod acp_install;
mod actions;
mod activity;
pub mod agent_panel;
mod agent_search;
mod attention;
mod attrs;
mod cards;
mod checkpoint;
mod choices;
mod codex;
mod commands;
mod compose;
mod composer;
mod context;
mod context_view;
mod dialogs;
mod dictated;
mod driven;
mod enlarge;
mod field;
mod figures;
mod flow;
mod format;
mod header;
#[cfg(any(test, feature = "headless"))]
pub mod headless;
mod host;
mod in_view;
mod leave;
mod links;
mod markdown;
pub mod memory;
mod mention;
mod menus;
mod model;
mod notify;
mod output_tab;
mod outside;
mod overlay;
#[cfg(feature = "own-agent")]
mod own;
#[cfg(feature = "own-agent")]
pub mod own_agent;
pub mod plan;
mod plan_plus;
mod refresh;
mod registry;
mod remote_transcript;
mod requests;
mod rewind;
mod rewind_actions;
mod row;
mod source;
mod status;
mod steer;
mod stop;
pub mod style;
mod suggest;
mod tab;
mod tab_driven;
mod tab_parking;
#[cfg(feature = "selftest")]
mod tab_probe;
mod tab_ref;
mod tab_session;
mod tab_shell;
mod tab_trust;
mod target;
mod task_output;
mod text;
mod text_size;
mod timeline;
#[cfg(feature = "selftest")]
mod timeline_probe;
mod ui;
mod usage;
mod waiting;
pub mod work;

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use ide_ui_common::workspace_host::{AsWorkspace, Notices, Workspace};

pub use acp::{AcpAgent, Agent, AgentLook, agent_name, set_offer};
pub use acp_install::{confirm_install, fetch_register, install_plan, progress_text};
pub(crate) use actions::ask_text;
pub use activity::{activity_count, activity_section};
pub use agent_panel::{past_session, wait_for_writes};
pub use cards::request::scope_name;
pub use cards::{notice_text, window_name};
#[cfg(feature = "checkpoints")]
pub use checkpoint::{checkpoints_of, restore_checkpoint, with_checkpoints};
pub use compose::{LastWrites, keep_for_next_start};
pub use dialogs::remove_claude_rule;
pub use driven::{Attach, Link, Rested, Sessions, Sleeper, Then, Unreached, Unsent, mismatch};
pub use field::{ComposeField, ComposerOwner, ComposerSetup};
pub use format::{age, elapsed, percent, tokens};
pub(crate) use format::{short_age, time_of_day};
pub use host::{
    AgentChoice, CheckpointsHost, ChoicesHost, ContextHost, DictatedField, Dictation, DictationHost, Hit, Host,
    OwnAgentHost, SessionEventsHost, StateHost, TrustPolicyHost, ViewsHost, host, install, state,
};
pub use ide_ui_common::workspace_host::AgentStatus;
pub use model::outbox::ASK_WITHIN;
pub use outside::{ci_log, terminal_block};
#[cfg(feature = "own-agent")]
pub use own::{fill_menu as fill_own_menu, menu_choice as own_menu_choice};
pub use requests::hears_reasons;
pub use source::Resume;
pub use steer::{
    PlanReply, Refused, Reply, Setting, Settings, answer_questions, answer_request, answer_request_text, configure,
    declinable, decline_request, finished, hear_answer, modes, prompt_commands, send_remote_then, set_mode, settings,
};
pub use stop::Stop;
pub use tab::AgentTab;
pub use tab_driven::{attach, retry_unclear, session_changed, session_fed, session_link_changed, session_resynced};
pub use tab_parking::{
    server_tab_rests, server_tab_runs, session_needed, session_rested, session_rests, session_shown,
};
pub use text_size::{CHAT_FONT_MAX, CHAT_FONT_MIN, CHAT_FONT_SIZE, current as text_size, set_text_size};
pub use ui::{framed, icon, insets, separator};
pub use usage::{Window as UsageWindowShare, account_usage, ask_usage, learn_usage, learn_usage_soon};

/// An agent tab as the restored state keeps it, opened again by resuming its session.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct KeptSession {
    /// The agent's id for the session.
    pub session: String,
}

/// Every open agent tab, in the order they were opened; a tab leaves when it is closed.
#[derive(Default)]
pub(crate) struct AgentTabs {
    tabs: RefCell<Vec<Rc<AgentTab>>>,
    keys: ide_ui_common::registry::Serial,
}

/// The number of an agent tab; never reused while the app runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AgentKey(u64);

impl AgentKey {
    /// The number under which the agent tab is known, for a tag or a name.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// The state of the agent tabs in the running app, what they show and the Agents panels, which the app keeps and
/// hands out through `StateHost::state`.
#[derive(Default)]
pub struct State {
    agent_panels: agent_panel::AgentPanels,
    agent_tabs: AgentTabs,
    plan: plan::PlanState,
    enlarged_picture: enlarge::EnlargedPicture,
    figures: Rc<figures::Figures>,
    context_gauges: context_view::ContextGauges,
    page_selections: context::PageSelections,
    usage: usage::Usage,
    #[cfg(feature = "selftest")]
    rewind_alerts: rewind_actions::RewindAlerts,
    /// The app's registry, where the agent tabs run their sessions, once the app handed it over.
    sessions: RefCell<Option<Rc<dyn Sessions>>>,
    /// The registry the crate keeps where the app hands over none, made as the first tab opens.
    local: RefCell<Option<Rc<registry::Local>>>,
    /// What [`agents`] found for each base path, until [`agents_changed`].
    offered: agent_search::Offered,
    /// The checkpoints of each folder a tab works in.
    #[cfg(feature = "checkpoints")]
    checkpoints: RefCell<std::collections::HashMap<std::path::PathBuf, checkpoint::Store>>,
}

impl State {
    /// Makes `sessions` the registry the agent tabs opened from now on start their sessions in; once, as the app
    /// starts. Without it the crate keeps a registry of its own.
    pub fn install_sessions(&self, sessions: Rc<dyn Sessions>) {
        *self.sessions.borrow_mut() = Some(sessions);
    }

    /// The key of an agent tab that opens now, which no tab had before, and the registry it starts its session in.
    pub(crate) fn admit(&self) -> (AgentKey, Option<Rc<dyn Sessions>>) {
        let sessions = self.sessions.borrow().clone().unwrap_or_else(|| {
            let local: Rc<dyn Sessions> = self.local.borrow_mut().get_or_insert_with(registry::Local::new).clone();
            local
        });
        (AgentKey(self.agent_tabs.keys.next()), Some(sessions))
    }

    /// The registry the crate keeps, once a tab made it.
    pub(crate) fn registry(&self) -> Option<Rc<registry::Local>> {
        self.local.borrow().clone()
    }

    pub(crate) fn tab(&self, key: AgentKey) -> Option<Rc<AgentTab>> {
        self.agent_tabs.tabs.borrow().iter().find(|t| t.key == key).cloned()
    }

    /// Every open agent tab, in the order they were opened.
    pub(crate) fn tabs(&self) -> Vec<Rc<AgentTab>> {
        self.agent_tabs.tabs.borrow().clone()
    }

    /// The open agent tabs of `controller`'s workspace.
    pub(crate) fn tabs_of(&self, controller: &Workspace) -> Vec<Rc<AgentTab>> {
        self.tabs().into_iter().filter(|t| t.belongs_to(controller)).collect()
    }
}

/// Opens an agent tab with a new Claude session in the workspace's base path, or with the past session `resume`.
pub fn open_tab(controller: &(impl AsWorkspace + ?Sized), resume: Option<Resume>) -> Option<Rc<AgentTab>> {
    open_agent(controller, Agent::Claude, resume)
}

/// Opens an agent tab with a new session of `agent` in the workspace's base path, or with its past session `resume`;
/// a tab that shows `resume` already comes to the front instead.
pub fn open_agent(
    controller: &(impl AsWorkspace + ?Sized),
    agent: Agent,
    resume: Option<Resume>,
) -> Option<Rc<AgentTab>> {
    open_agent_with(&host::state(), &controller.as_workspace(), agent, resume)
}

/// `open_agent` among the agent tabs `state` holds.
pub(crate) fn open_agent_with(
    state: &Rc<State>,
    controller: &Workspace,
    agent: Agent,
    resume: Option<Resume>,
) -> Option<Rc<AgentTab>> {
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
pub fn restore_agent(controller: &(impl AsWorkspace + ?Sized), agent: Agent, resume: Resume) -> Option<Rc<AgentTab>> {
    let state = host::state();
    open_new(&controller.as_workspace(), &state, agent, Some(resume), |tab| {
        tab.parking.start_parked(tab)
    })
}

/// Opens the tab `kept` names again in the workspace, with the agent its thread names; `None` when the session is
/// no longer in the base path's past sessions. Reads the disk.
pub fn restore(controller: &(impl AsWorkspace + ?Sized), kept: &KeptSession) -> Option<Rc<AgentTab>> {
    let controller = controller.as_workspace();
    let root = controller.project_root()?;
    let (agent, resume) = past_session(&root, &kept.session)?;
    restore_agent(&controller, agent, resume)
}

fn open_new(
    controller: &Workspace,
    state: &Rc<State>,
    agent: Agent,
    resume: Option<Resume>,
    start: fn(&AgentTab),
) -> Option<Rc<AgentTab>> {
    let tab = AgentTab::open(controller, state, agent, resume)?;
    started(controller, state, &tab, start);
    Some(tab)
}

/// Keeps `tab` among the agent tabs `state` holds, starts it with `start` and tells the workspace.
fn started(controller: &Workspace, state: &State, tab: &Rc<AgentTab>, start: fn(&AgentTab)) {
    state.agent_tabs.tabs.borrow_mut().push(tab.clone());
    start(tab);
    changed(state, controller);
}

/// Opens an agent tab with the app's own agent (E6), talking to `choice` or else to the model new threads start with.
#[cfg(feature = "own-agent")]
pub fn open_own(
    controller: &(impl AsWorkspace + ?Sized),
    choice: Option<crate::own_agent::ModelChoice>,
) -> Option<Rc<AgentTab>> {
    let controller = &controller.as_workspace();
    let state = host::state();
    let tab = AgentTab::open(controller, &state, Agent::Own, None)?;
    tab.state.borrow_mut().pick_own(choice);
    started(controller, &state, &tab, |tab| tab.launcher.start(tab));
    Some(tab)
}

/// Opens an agent tab with a new session of `agent` that works in `cwd`, such as a thread's worktree (I1), titled
/// `title`.
pub fn open_agent_in(
    controller: &(impl AsWorkspace + ?Sized),
    agent: Agent,
    cwd: std::path::PathBuf,
    title: Option<&str>,
) -> Option<Rc<AgentTab>> {
    let controller = &controller.as_workspace();
    let state = host::state();
    let tab = AgentTab::open_in(controller, &state, agent, cwd, None)?;
    if let Some(title) = title {
        tab.set_custom_title(&state, title);
    }
    started(controller, &state, &tab, |tab| tab.launcher.start(tab));
    Some(tab)
}

/// Whether an open agent tab works in `folder`.
pub fn working_in(folder: &Path) -> bool {
    host::state().tabs().iter().any(|tab| tab.cwd() == folder)
}

/// The agents of the "+" menu's presets, Codex and OpenCode among them, in the order `open_preset` counts.
pub(crate) fn preset_agents() -> Vec<(Agent, AcpAgent)> {
    AcpAgent::menu()
}

/// Opens an agent tab with the agent of the "+" menu's presets at `index`.
pub fn open_preset(controller: &(impl AsWorkspace + ?Sized), index: usize) -> Option<Rc<AgentTab>> {
    let (agent, _) = preset_agents().into_iter().nth(index)?;
    open_agent(controller, agent, None)
}

/// Whether `agent` is installed and set up, as the menus of new tabs list only such agents: its program is there
/// outside every project, or the own agent has a provider.
pub fn installed(agent: &Agent) -> bool {
    #[cfg(feature = "own-agent")]
    if agent.is_own() {
        return own::set_up();
    }
    let env = &ide_ui_common::workspace_host::environment(std::time::Duration::ZERO)[..];
    agent.installed(env, &ide_core::home())
}

/// The agents of the "+" menu's presets that are installed and offered, with their place among all presets.
pub fn installed_presets() -> Vec<(usize, String)> {
    preset_agents()
        .into_iter()
        .enumerate()
        .filter(|(_, (agent, _))| agent.offered() && installed(agent))
        .map(|(index, (agent, _))| (index, agent.name().to_string()))
        .collect()
}

/// The agents of the "+" menu's presets in its order, each with whether it can be opened: it is there or can be
/// installed.
pub fn preset_menu_agents() -> Vec<(Agent, bool)> {
    let env = &ide_ui_common::workspace_host::environment(std::time::Duration::ZERO)[..];
    let cwd = &ide_core::home();
    preset_agents()
        .into_iter()
        .map(|(agent, acp)| {
            let usable = !matches!(
                ide_session::install::availability(&acp, env, cwd),
                ide_session::install::Availability::Unavailable(_)
            );
            (agent, usable)
        })
        .collect()
}

/// The agents of the "+" menu's presets, and whether each can be opened: it is there or can be installed.
pub fn preset_menu() -> Vec<(String, bool)> {
    let env = &ide_ui_common::workspace_host::environment(std::time::Duration::ZERO)[..];
    let cwd = &ide_core::home();
    preset_agents()
        .into_iter()
        .map(|(agent, acp)| {
            let usable = !matches!(
                ide_session::install::availability(&acp, env, cwd),
                ide_session::install::Availability::Unavailable(_)
            );
            (agent.name().to_string(), usable)
        })
        .collect()
}

/// Claude's own program on the login shell's PATH in `env` or where its installer puts it.
pub fn claude_program(env: &[(String, String)]) -> Option<std::path::PathBuf> {
    ide_session::prepare::find_claude(env)
}

/// The agents a new tab in the workspace at `base` can run, in the order the menu lists them: Claude, Codex and
/// OpenCode where their programs are on the login shell's PATH outside `base` or installed by the app, then the ACP
/// agents found there, then those the app installed from the registry; each only while the settings offer it. Found
/// once per base path until [`agents_changed`]; what is found before the login shell's environment is known stands in
/// until a search on a thread of its own replaces it once it is.
pub fn agents(base: &Path) -> Vec<Agent> {
    let state = host::state();
    if let (Some(found), search) = state.offered.lookup(base) {
        if search {
            agent_search::search(&state, base);
        }
        return found;
    }
    let found = find_agents(base);
    let known = ide_ui_common::workspace_host::try_environment(std::time::Duration::ZERO).is_some();
    state.offered.keep(base, found.clone(), known);
    if !known {
        agent_search::search(&state, base);
    }
    found
}

/// [`agents`] without looking for the programs on this thread, as a menu that validates asks: what was found last, or
/// `None` while a search on a thread of its own looks for them; `state` is the app's state of the agent tabs.
pub fn agents_found(state: &Rc<State>, base: &Path) -> Option<Vec<Agent>> {
    let (found, search) = state.offered.lookup(base);
    if search {
        agent_search::search(state, base);
    }
    found
}

/// Has [`agents`] look for the programs again: the login shell's PATH became known, the settings or a remote
/// workspace's connection changed, or an agent was installed, updated or rolled back, or the registry fetched.
pub fn agents_changed() {
    host::state().offered.clear();
}

/// How often [`agents`] looked for the programs, for the self-test.
#[cfg(feature = "selftest")]
static SEARCHES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How often [`agents`] looked for the programs since the start, for the self-test.
#[cfg(feature = "selftest")]
pub fn agent_searches() -> u64 {
    SEARCHES.load(std::sync::atomic::Ordering::Relaxed)
}

fn find_agents(base: &Path) -> Vec<Agent> {
    #[cfg(feature = "selftest")]
    SEARCHES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let env = &environment_for(base, std::time::Duration::ZERO)[..];
    let mut agents: Vec<Agent> = [Agent::Claude, Agent::Codex, Agent::OpenCode]
        .into_iter()
        .filter(|agent| agent.offered() && agent.installed(env, base))
        .collect();
    agents.extend(
        AcpAgent::presets()
            .into_iter()
            .map(Agent::Acp)
            .filter(|agent| agent.offered() && agent.installed(env, base)),
    );
    // The agents the app installed live on this Mac; a remote workspace has only those on the other machine.
    if ide_remote::registry::bin_for(base).is_none() {
        agents.extend(
            AcpAgent::installed_entries()
                .into_iter()
                .map(Agent::Acp)
                .filter(|agent| agent.offered() && agent.installed(env, base)),
        );
    }
    agents
}

/// The login shell's environment for a session in `folder`, as the machine of a remote workspace has it, waiting at
/// most `wait` for the login shell.
pub(crate) fn environment_for(folder: &Path, wait: std::time::Duration) -> Vec<(String, String)> {
    ide_remote::registry::environment(folder, ide_ui_common::workspace_host::environment(wait))
}

/// `environment_for` with what the folder's direnv or mise files add (E376), for the agent a session starts; may run
/// those tools, so only off the main thread; `cancel` stops them, as when the tab closes before its session starts.
pub(crate) fn session_environment(
    folder: &Path,
    wait: std::time::Duration,
    cancel: &ide_core::Cancel,
) -> Vec<(String, String)> {
    ide_remote::registry::environment(
        folder,
        ide_ui_common::workspace_host::environment_in(folder, wait, Some(cancel)),
    )
}

/// Has the agent tabs working in `base` whose session ended start it again, continuing their conversation, once they
/// are in front or get a prompt, as when a remote workspace's connection came back; parked tabs stay parked. Tabs that
/// waited for the user to let the workspace run programs on its server start at once once that is allowed.
pub fn resume_in(base: &Path) {
    for tab in all().into_iter().filter(|tab| tab.cwd.starts_with(base)) {
        let (ended, waits) = {
            let state = tab.state.borrow();
            let waits = matches!(state.problem(), Some(crate::source::Problem::NotRunThere));
            (matches!(state.source(), crate::source::Source::Idle), waits)
        };
        if waits {
            if crate::host::host().runs_there(&tab.cwd) == Some(true) {
                tab.launcher.start(&tab);
            }
        } else if ended && !tab.parking.is_parked() {
            tab.parking.defer();
            tab.parking.wake_deferred(&tab);
        }
    }
}

/// The trust of `workspace` changed: its agent tabs open now show it and start their sessions again with the
/// configuration it now allows; tabs that open later, as a restored workspace's do, start with it anyway.
pub fn trust_changed(workspace: &Workspace) {
    let keys: Vec<AgentKey> = of_workspace(workspace).iter().map(|tab| tab.key).collect();
    if keys.is_empty() {
        return;
    }
    ide_ui_common::util::main_soon(move || {
        for tab in keys.into_iter().filter_map(get) {
            tab.trust_note.moved(&tab);
        }
    });
}

fn get(key: AgentKey) -> Option<Rc<AgentTab>> {
    host::state().tab(key)
}

pub fn all() -> Vec<Rc<AgentTab>> {
    host::state().tabs()
}

pub fn of_workspace(controller: &(impl AsWorkspace + ?Sized)) -> Vec<Rc<AgentTab>> {
    host::state().tabs_of(&controller.as_workspace())
}

/// A tab of `controller`'s window came to the front: an AI tab whose composer kept the focus offers the editor's
/// selection again, since the focus of a window tab does not move when another tab comes forward.
pub fn came_to_front(state: &State, controller: &(impl AsWorkspace + ?Sized)) {
    for tab in state.tabs_of(&controller.as_workspace()) {
        if tab.composer.has_focus() {
            tab.offer_selection();
        }
    }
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

/// Forgets the tab with `key` among the agent tabs `state` holds and ends its session.
fn remove(state: &State, key: AgentKey) {
    let removed = {
        let mut tabs = state.agent_tabs.tabs.borrow_mut();
        tabs.iter()
            .position(|t| t.key == key)
            .map(|position| tabs.remove(position))
    };
    if let Some(tab) = removed {
        tab.close();
        tab.parking.close(&tab);
        host::host().thread_changed(&tab);
        if let Some(controller) = tab.controller() {
            plan::close_docs(state, &controller, key);
            changed(state, &controller);
        }
        ide_core::memory::give_back_soon();
    }
}

/// Whether `tab` works or holds prompts back that may still go out: queued, handed to its session or unclear.
pub fn holds_prompts(tab: &AgentTab) -> bool {
    let state = tab.state.borrow();
    state.running()
        || !state.queue().is_empty()
        || state.handed_turn().is_some()
        || !state.outbox_unclear_list().is_empty()
}

/// The agent tabs of the workspace that work now, by title: a turn, a subagent or background work that runs.
pub fn running_in(controller: &(impl AsWorkspace + ?Sized)) -> Vec<String> {
    of_workspace(controller)
        .into_iter()
        .filter(|tab| works(tab))
        .map(|tab| tab.title())
        .collect()
}

/// The agent tabs of every workspace that work now, by title, as quitting asks.
pub fn running() -> Vec<String> {
    all()
        .into_iter()
        .filter(|tab| works(tab) && !outlives_app(tab))
        .map(|tab| tab.title())
        .collect()
}

/// Whether `tab` works; a tab on a session of the registry it did not start leaves that to the registry's owner,
/// which names the session once (C58).
fn works(tab: &AgentTab) -> bool {
    if tab.is_driven() {
        return false;
    }
    let thread = tab.view_snapshot();
    thread.busy() || tab::delegates(&thread)
}

/// Whether the tab's own session runs on when the app quits.
fn outlives_app(tab: &AgentTab) -> bool {
    tab.state
        .borrow()
        .source()
        .tab_session()
        .is_some_and(driven::Driven::outlives_app)
}

/// Ends the sessions of a workspace that closes and lets go of its Agents panel.
pub fn workspace_closed(controller: &(impl AsWorkspace + ?Sized)) {
    let state = host::state();
    let workspace = controller.as_workspace();
    for tab in state.tabs_of(&workspace) {
        remove(&state, tab.key);
    }
    agent_panel::detach(&state, &workspace);
}

/// Ends every session as the app quits; their processes get the supervisor's grace.
pub fn quit() {
    let state = host::state();
    for tab in state.tabs() {
        remove(&state, tab.key);
    }
    if let Some(registry) = state.registry() {
        registry.stop_all();
    }
}

/// Tells the Agents panel among those `state` holds and the workspace's sidebar and activity that sessions changed.
fn changed(state: &State, controller: &Workspace) {
    agent_panel::refresh(state, controller);
    controller.refresh_activity();
}

/// Catches up the tab in front after the app switched workspaces or tabs.
pub fn show_pending(controller: &(impl AsWorkspace + ?Sized)) {
    for tab in of_workspace(controller).iter().filter(|tab| tab.is_shown()) {
        tab.show_pending();
    }
}

/// Opens the list of `part` of the session in the agent tab the workspace shows, among those `state` holds.
pub fn show_work(state: &State, controller: &(impl AsWorkspace + ?Sized), part: work::Part) {
    if let Some(tab) = state
        .tabs_of(&controller.as_workspace())
        .into_iter()
        .find(|t| t.is_shown())
    {
        tab.show_work(part, None);
    }
}

/// Whether the workspace shows an agent tab, among those `state` holds, whose list of `part` has anything to show.
pub fn can_show_work(state: &State, controller: &(impl AsWorkspace + ?Sized), part: work::Part) -> bool {
    (state.tabs_of(&controller.as_workspace()))
        .into_iter()
        .find(|t| t.is_shown())
        .is_some_and(|t| t.has_work(part))
}

/// Moves the keyboard focus into the composer of the agent tab in front, or back out of it (⌘Esc); opens a Claude
/// tab when the workspace has none.
pub fn toggle_focus(controller: &(impl AsWorkspace + ?Sized)) {
    let controller = &controller.as_workspace();
    let state = host::state();
    let tabs = state.tabs_of(controller);
    if let Some(focused) = tabs.iter().find(|t| t.composer_has_focus()) {
        focused.leave_focus();
        return;
    }
    let shown = tabs.iter().find(|t| t.is_shown()).or_else(|| tabs.last()).cloned();
    match shown {
        Some(tab) => {
            tab.select();
            tab.focus_composer();
        }
        None => {
            if let Some(tab) = open_agent_with(&state, controller, Agent::Claude, None) {
                tab.focus_composer();
            }
        }
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;
