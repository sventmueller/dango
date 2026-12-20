//! How an agent tab takes in a session of the registry: its own, on any path, or one it did not start, such as a work
//! order's (E184), which it shows from its feed, wearing the order's badge and keeping mode and sandbox as the order
//! set them. The feed's first batch is the snapshot; the signals come with it.

use std::rc::Rc;

use ide_session::{FailureKind, PathKind, SessionId, Signal};
use ide_thread::Change;
use ide_ui_common::workspace_host::AsWorkspace;

use super::acp::Agent;
use super::driven::{Attach, Driven};
use super::source::{self, Problem, Source};
use super::tab::AgentTab;

/// Opens an agent tab on the running session `attach` names in `controller`'s workspace, or brings the tab on it
/// to the front; `done` gets the tab on the main thread, later where the registry is in another process (E430), and
/// `None` when the session is gone or has ended. `state` holds the agent tabs.
pub fn attach(
    controller: &(impl AsWorkspace + ?Sized),
    state: &Rc<crate::State>,
    attach: Attach,
    done: impl FnOnce(Option<Rc<AgentTab>>) + 'static,
) {
    let controller = controller.as_workspace();
    let open = (state.agent_tabs.tabs.borrow().iter())
        .find(|tab| tab.belongs_to(&controller) && tab.driven_session() == Some(attach.session))
        .cloned();
    if let Some(tab) = open {
        tab.select();
        return done(Some(tab));
    }
    let (state, title) = (Rc::clone(state), attach.title.clone());
    Driven::subscribe_then(&attach, move |driven| {
        done(driven.and_then(|driven| open_on(&controller, &state, driven, title)));
    });
}

/// Opens an agent tab in `controller`'s workspace on the session `driven` follows, titled `title`.
fn open_on(
    controller: &ide_ui_common::workspace_host::Workspace,
    state: &Rc<crate::State>,
    driven: Driven,
    title: String,
) -> Option<Rc<AgentTab>> {
    let Some(thread) = driven.snapshot() else {
        driven.leave();
        return None;
    };
    let cwd = thread.cwd().to_path_buf();
    let badge = driven.badge().to_string();
    let source = Source::Driven(driven);
    let tab = AgentTab::shared(AgentTab::build(controller, state, Agent::Claude, cwd, thread, source));
    {
        let mut tab_state = tab.state.borrow_mut();
        tab_state.set_custom_title(title);
        if !tab_state.sandbox() {
            tab_state.toggle_sandbox();
        }
    }
    tab.header.set_badge(Some(&badge));
    tab.add_to_window(state, controller);
    state.agent_tabs.tabs.borrow_mut().push(tab.clone());
    tab.take_feed();
    super::changed(state, controller);
    tab.select();
    Some(tab)
}

/// Hands the agent tabs on `session` what its driver published for them, after the registry's flush of it; a tab on a
/// session the registry let go shows it as ended.
pub fn session_fed(state: &crate::State, session: SessionId) {
    let tabs: Vec<Rc<AgentTab>> = (state.agent_tabs.tabs.borrow().iter())
        .filter(|tab| fed_session(tab) == Some(session))
        .cloned()
        .collect();
    for tab in tabs {
        tab.take_feed();
    }
}

/// Shows the agent tabs on `session` how their registry reaches it now (E425, E426, E434); once it does again, a tab
/// sends what waited in its queue.
pub fn session_link_changed(state: &crate::State, session: SessionId) {
    let tabs: Vec<Rc<AgentTab>> = (state.agent_tabs.tabs.borrow().iter())
        .filter(|tab| fed_session(tab) == Some(session))
        .cloned()
        .collect();
    for tab in tabs {
        crate::flow::link_changed(&*tab);
    }
}

/// Asks after the prompts whose outcome stayed unclear in every agent tab whose registry takes commands now (E424).
pub fn retry_unclear(state: &crate::State) {
    let tabs: Vec<Rc<AgentTab>> = state.agent_tabs.tabs.borrow().iter().cloned().collect();
    for tab in tabs {
        if tab.state.borrow().source().link().reaches() {
            resend_unclear(&tab);
        }
    }
}

/// Shows the agent tabs on `session` what their registry learned of it apart from its feed, such as the own agent's
/// policy (E430).
pub fn session_changed(state: &crate::State, session: SessionId) {
    let tabs: Vec<Rc<AgentTab>> = (state.agent_tabs.tabs.borrow().iter())
        .filter(|tab| fed_session(tab) == Some(session))
        .cloned()
        .collect();
    for tab in tabs {
        tab.refresh();
        super::dialogs::session_ready(&tab);
    }
}

/// Asks the agent tabs on `session` where the message their session holds stands, after their feed missed a batch
/// whose signal may have said it (E427).
pub fn session_resynced(state: &crate::State, session: SessionId) {
    let tabs: Vec<Rc<AgentTab>> = (state.agent_tabs.tabs.borrow().iter())
        .filter(|tab| fed_session(tab) == Some(session))
        .cloned()
        .collect();
    for tab in tabs {
        ask_delivery(&tab);
    }
}

/// Shows `text` in the windows of the agent tabs on `session`, as for what its registry refused after the tab went on
/// (E430).
pub(crate) fn tell_tabs(session: SessionId, text: &str) {
    for tab in crate::all() {
        if fed_session(&tab) == Some(session)
            && let Some(controller) = tab.controller()
        {
            ide_ui_common::workspace_host::Notices::show_notice(&controller, text);
        }
    }
}

impl AgentTab {
    /// Shows in the head how the registry reaches the tab's session.
    pub(crate) fn show_link(&self) {
        let link = self.state.borrow().source().link();
        self.header.set_link(&link);
    }

    /// Reads the session again after its server and the app did not understand each other (E471).
    pub(crate) fn read_again(&self) {
        let driven = {
            let state = self.state.borrow();
            let source = state.source();
            source.tab_session().or_else(|| source.driven()).cloned()
        };
        // The registry shows the new link in this tab, which borrows the state anew.
        if let Some(driven) = driven {
            driven.read_again();
        }
    }

    /// Whether the tab follows a session of the registry it did not start; it stays so after the session ended.
    pub(crate) fn is_driven(&self) -> bool {
        self.state.borrow().source().driven().is_some()
    }

    /// The registry's session the tab follows.
    pub(crate) fn driven_session(&self) -> Option<SessionId> {
        self.state.borrow().source().driven().map(Driven::id)
    }

    /// Takes in what the session's feed holds for the tab: the snapshot first, then the changes since.
    pub(crate) fn take_feed(&self) {
        let own = self.state.borrow().source().tab_session().cloned();
        if let Some(own) = own {
            return take_own_feed(self, &own);
        }
        let Some(driven) = self.state.borrow().source().driven().cloned() else {
            return;
        };
        take_driven_feed(self, &driven);
    }
}

/// Sends again, under the same id, each prompt whose outcome stayed unclear; see [`crate::flow::resend_unclear`].
pub(crate) fn resend_unclear(tab: &AgentTab) {
    crate::flow::resend_unclear(tab);
}

fn ask_delivery(tab: &AgentTab) {
    crate::flow::ask_delivery(tab);
}

/// The registry's session whose feed the tab takes in: one it follows, or its own.
pub(crate) fn fed_session(tab: &AgentTab) -> Option<SessionId> {
    let state = tab.state.borrow();
    state
        .source()
        .tab_session()
        .or_else(|| state.source().driven())
        .map(Driven::id)
}

/// Takes in what a session the tab did not start reported since the last time.
fn take_driven_feed(tab: &AgentTab, driven: &Driven) {
    let Some(batch) = driven.take() else {
        tab.refresh();
        return;
    };
    let learned = (batch.signals.iter()).any(|signal| matches!(signal, Signal::Ready | Signal::Capabilities));
    let ended = (batch.signals.iter()).any(|signal| matches!(signal, Signal::Ended { .. }));
    for signal in &batch.signals {
        match signal {
            Signal::Failed { message, .. } => ide_core::diag::report("an order's session", message),
            Signal::AnswerFailed { message, .. } => ide_core::diag::report("answering a request", message),
            _ => {}
        }
    }
    if learned {
        tab.state.borrow_mut().learn();
    }
    let changes: &[Change] = &batch.changes;
    tab.absorb(batch.thread, changes);
    super::dialogs::requests_changed(tab);
    if ended {
        crate::flow::give_up_unclear(tab);
    }
    if learned || ended {
        tab.refresh();
    }
    if learned {
        super::dialogs::session_ready(tab);
        super::dialogs::goal_changed(tab);
        ask_commands(tab);
    }
}

/// Takes in what the tab's own session reported since the last time, as its events did when the tab ran the
/// session itself.
fn take_own_feed(tab: &AgentTab, own: &Driven) {
    let Some(batch) = own.take() else {
        tab.refresh();
        return;
    };
    take_batch(tab, own, batch);
}

/// Notes in `heard` what `signal` of the tab's own session on `path` means, and hands on at once what concerns the
/// message the driver took and the end of a sign-in.
fn hear(tab: &AgentTab, signal: Signal, path: PathKind, heard: &mut Heard) {
    let Some(signal) = crate::flow::heard(tab, signal) else {
        return;
    };
    match signal {
        Signal::Capabilities => heard.learned = true,
        Signal::RemoteControl => {
            heard.remote = true;
            tab.codex_remote.heard();
        }
        Signal::Failed {
            kind: FailureKind::RewindRejected(why),
            ..
        } => heard.refused = Some(why),
        Signal::Failed { message, kind } => heard.problem = problem_of(tab, path, message, &kind),
        Signal::SignIn { server, outcome } => super::dialogs::signed_in(tab, server.as_deref(), outcome),
        #[cfg(feature = "own-agent")]
        Signal::RuleAdded(rule) => crate::own_agent::add_rule(&tab.cwd, rule),
        #[cfg(feature = "checkpoints")]
        Signal::CheckpointFinished { started, finished, .. } => {
            tab.state.borrow_mut().checkpoint_finished(&started, &finished);
            crate::checkpoint::review::turn_finished(tab, &finished);
        }
        #[cfg(feature = "checkpoints")]
        Signal::CheckpointFailed { message, .. } => ide_core::diag::report("checkpoint of a turn", message),
        Signal::Ended { stderr } => {
            heard.ended = Some(stderr);
        }
        _ => {}
    }
}

/// What a failure the session on `path` reports, in the words `message`, means for the tab.
fn problem_of(tab: &AgentTab, path: PathKind, message: String, kind: &FailureKind) -> Option<Problem> {
    match path {
        PathKind::Claude | PathKind::Replay => source::problem_of(kind),
        PathKind::Codex | PathKind::OpenCode => Some(Problem::Start(message)),
        PathKind::Acp => tab.launcher.acp_problem(tab, message, kind),
        #[cfg(feature = "own-agent")]
        PathKind::Own => {
            ide_core::diag::report("the own agent", message);
            None
        }
        PathKind::Scripted => None,
        #[cfg(not(feature = "own-agent"))]
        #[expect(
            clippy::allow_attributes,
            reason = "only ide-session's feature `own-agent`, which another crate may turn on, makes it reachable"
        )]
        #[allow(unreachable_patterns, reason = "the own agent, which this build does not offer")]
        _ => Some(Problem::Start(message)),
    }
}

/// Takes in what the tab's own Claude session, or the recording that plays instead, reported.
fn take_claude(tab: &AgentTab, heard: Heard, thread: std::sync::Arc<ide_thread::Thread>, changes: &[Change]) {
    if let Some(why) = heard.refused {
        crate::rewind::rewind_refused(tab, &why);
        return;
    }
    if heard.learned {
        tab.state.borrow_mut().learn();
    }
    if heard.problem.is_some() {
        tab.set_problem(heard.problem);
    }
    tab.absorb(thread, changes);
    super::dialogs::requests_changed(tab);
    if heard.learned {
        tab.refresh();
        super::dialogs::session_ready(tab);
        ask_commands(tab);
    } else if heard.remote {
        tab.refresh_remote();
    }
}

/// Takes in what the tab's own session on another path than Claude reported: Codex, OpenCode or ACP.
fn take_other(tab: &AgentTab, heard: Heard, thread: std::sync::Arc<ide_thread::Thread>, changes: &[Change]) {
    if heard.learned {
        tab.state.borrow_mut().learn();
        let handle = tab.state.borrow().source().handle();
        if let Some(handle) = handle {
            ide_session::history::remember_threads(&handle, &tab.cwd);
        }
        if tab.agent.is_acp() {
            crate::acp::acp_apply_choice(tab);
            tab.send_queued();
        }
    }
    if heard.problem.is_some() {
        tab.set_problem(heard.problem);
    }
    tab.absorb(thread, changes);
    super::dialogs::requests_changed(tab);
    if heard.learned {
        tab.refresh();
        super::dialogs::session_ready(tab);
        super::dialogs::goal_changed(tab);
        ask_commands(tab);
    } else if heard.remote {
        tab.refresh_remote();
    }
    if let Some(stderr) = heard.ended {
        tab.launcher.acp_ended(tab, &stderr);
    }
    tab.codex_remote.move_if_idle(tab);
}

/// What the signals of one batch of the tab's own session said, beyond what is handed on at once.
#[derive(Default)]
struct Heard {
    /// What the agent offers changed.
    learned: bool,
    /// Remote Control changed.
    remote: bool,
    /// What keeps the session from working.
    problem: Option<Problem>,
    /// Why Claude refused to rewind.
    refused: Option<String>,
    /// The end of the agent's error output, once its process ended.
    ended: Option<String>,
}

/// Takes in the first batch of `tab`'s own session that just started: its snapshot, then its signals, which a session
/// in the server already carries there, such as that the agent is ready.
pub(crate) fn take_first(tab: &AgentTab, own: &Driven, first: ide_session::Batch) {
    tab.absorb(first.thread.clone(), &[Change::Cleared]);
    let signals = ide_session::Batch {
        changes: Vec::new(),
        ..first
    };
    take_batch(tab, own, signals);
}

fn take_batch(tab: &AgentTab, own: &Driven, batch: ide_session::Batch) {
    if batch.changes.is_empty() && batch.signals.is_empty() {
        return;
    }
    let mut heard = Heard::default();
    let path = own.kind();
    for signal in batch.signals {
        hear(tab, signal, path, &mut heard);
    }
    match own.kind() {
        PathKind::Claude | PathKind::Replay => take_claude(tab, heard, batch.thread, &batch.changes),
        _ => take_other(tab, heard, batch.thread, &batch.changes),
    }
}

/// A session on a server answers reads from what it kept and asks again behind them, so asking for the agent's own
/// commands and what the overlays read as the session starts has them there when they open.
fn ask_commands(tab: &AgentTab) {
    let _ = tab.menus.agent_commands(tab);
    super::dialogs::ask_ahead(tab);
}
