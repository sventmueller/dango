//! How an agent tab takes in a session of the registry: its own, on any path, or one it did not start, such as a work
//! order's (E184), which it shows from its feed, wearing the order's badge and keeping mode and sandbox as the order
//! set them. The feed's first batch is the snapshot; the signals come with it.

use std::rc::Rc;

use ide_core::explain::Explained;
use ide_session::{FailureKind, PathKind, SessionId, Signal, TurnId};
use ide_thread::Change;
use ide_ui_common::workspace_host::AsWorkspace;

use super::acp::Agent;
use super::checkpoint::Checkpoint;
use super::driven::{Attach, Driven};
use super::source::{self, Problem, Source};
use super::tab::AgentTab;

/// Opens an agent tab on the running session `attach` names in `controller`'s workspace, or brings the tab on it
/// to the front; `None` when the session is gone or has ended. `state` holds the agent tabs.
pub fn attach(
    controller: &(impl AsWorkspace + ?Sized),
    state: &Rc<crate::State>,
    attach: Attach,
) -> Option<Rc<AgentTab>> {
    let controller = &controller.as_workspace();
    let open = (state.agent_tabs.tabs.borrow().iter())
        .find(|tab| tab.belongs_to(controller) && tab.driven_session() == Some(attach.session))
        .cloned();
    if let Some(tab) = open {
        tab.select();
        return Some(tab);
    }
    let driven = Driven::subscribe(&attach)?;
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
        tab_state.set_custom_title(attach.title);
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
        .filter(|tab| tab.fed_session() == Some(session))
        .cloned()
        .collect();
    for tab in tabs {
        tab.take_feed();
    }
}

impl AgentTab {
    /// Whether the tab follows a session of the registry it did not start; it stays so after the session ended.
    pub(crate) fn is_driven(&self) -> bool {
        self.state.borrow().source().driven().is_some()
    }

    /// The registry's session the tab follows.
    pub(crate) fn driven_session(&self) -> Option<SessionId> {
        self.state.borrow().source().driven().map(Driven::id)
    }

    /// The registry's session whose feed the tab takes in: one it follows, or its own.
    fn fed_session(&self) -> Option<SessionId> {
        let state = self.state.borrow();
        state
            .source()
            .tab_session()
            .or_else(|| state.source().driven())
            .map(Driven::id)
    }

    /// Takes in what the session's feed holds for the tab: the snapshot first, then the changes since.
    pub(crate) fn take_feed(&self) {
        let own = self.state.borrow().source().tab_session().cloned();
        if let Some(own) = own {
            return self.take_own_feed(&own);
        }
        let Some(driven) = self.state.borrow().source().driven().cloned() else {
            return;
        };
        self.take_driven_feed(&driven);
    }

    /// Takes in what a session the tab did not start reported since the last time.
    fn take_driven_feed(&self, driven: &Driven) {
        let Some(batch) = driven.take() else {
            self.refresh();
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
            self.state.borrow_mut().learn();
        }
        let changes: &[Change] = &batch.changes;
        self.absorb(batch.thread, changes);
        super::dialogs::requests_changed(self);
        if learned || ended {
            self.refresh();
        }
        if learned {
            super::dialogs::session_ready(self);
            super::dialogs::goal_changed(self);
        }
    }

    /// Takes in what the tab's own session reported since the last time, as its events did when the tab ran the
    /// session itself.
    fn take_own_feed(&self, own: &Driven) {
        let Some(batch) = own.take() else {
            self.refresh();
            return;
        };
        take_batch(self, own, batch);
    }

    /// Notes in `heard` what `signal` of the tab's own session on `path` means, and hands on at once what concerns the
    /// message the driver took and the end of a sign-in.
    fn hear(&self, signal: Signal, path: PathKind, heard: &mut Heard) {
        match signal {
            Signal::Capabilities => heard.learned = true,
            Signal::RemoteControl => {
                heard.remote = true;
                self.codex_remote.heard();
            }
            Signal::Failed {
                kind: FailureKind::RewindRejected(why),
                ..
            } => heard.refused = Some(why),
            Signal::Failed { message, kind } => heard.problem = self.problem_of(path, message, &kind),
            Signal::SignIn { server, outcome } => super::dialogs::signed_in(self, server.as_deref(), outcome),
            #[cfg(feature = "own-agent")]
            Signal::RuleAdded(rule) => crate::own_agent::add_rule(&self.cwd, rule),
            #[cfg(feature = "checkpoints")]
            Signal::Delivered { turn, sent, checkpoint } => self.went_out(turn, sent, checkpoint),
            #[cfg(not(feature = "checkpoints"))]
            Signal::Delivered { turn, sent, .. } => self.went_out(turn, sent, None),
            #[cfg(feature = "checkpoints")]
            Signal::CheckpointFinished { started, finished, .. } => {
                self.state.borrow_mut().checkpoint_finished(&started, &finished);
                crate::checkpoint::review::turn_finished(self, &finished);
            }
            #[cfg(feature = "checkpoints")]
            Signal::CheckpointFailed { message, .. } => ide_core::diag::report("checkpoint of a turn", message),
            Signal::TurnEnded(end) => self.went_out(end.turn, Err(super::driven::gone()), None),
            Signal::Ended { stderr } => {
                let handed = self.state.borrow().handed_turn();
                if let Some(turn) = handed {
                    self.went_out(turn, Err(super::driven::gone()), None);
                }
                heard.ended = Some(stderr);
            }
            _ => {}
        }
    }

    /// What a failure the session on `path` reports, in the words `message`, means for the tab.
    fn problem_of(&self, path: PathKind, message: String, kind: &FailureKind) -> Option<Problem> {
        match path {
            PathKind::Claude | PathKind::Replay => source::problem_of(kind),
            PathKind::Codex | PathKind::OpenCode => Some(Problem::Start(message)),
            PathKind::Acp => self.launcher.acp_problem(self, message, kind),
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
    fn take_claude(&self, heard: Heard, thread: std::sync::Arc<ide_thread::Thread>, changes: &[Change]) {
        if let Some(why) = heard.refused {
            crate::rewind::rewind_refused(self, &why);
            return;
        }
        if heard.learned {
            self.state.borrow_mut().learn();
        }
        if heard.problem.is_some() {
            self.set_problem(heard.problem);
        }
        self.absorb(thread, changes);
        super::dialogs::requests_changed(self);
        if heard.learned {
            self.refresh();
            super::dialogs::session_ready(self);
        } else if heard.remote {
            self.refresh_remote();
        }
    }

    /// Takes in what the tab's own session on another path than Claude reported: Codex, OpenCode or ACP.
    fn take_other(&self, heard: Heard, thread: std::sync::Arc<ide_thread::Thread>, changes: &[Change]) {
        if heard.learned {
            self.state.borrow_mut().learn();
            let handle = self.state.borrow().source().handle();
            if let Some(handle) = handle {
                ide_session::history::remember_threads(&handle, &self.cwd);
            }
            if self.agent.is_acp() {
                crate::acp::acp_apply_choice(self);
                self.send_queued();
            }
        }
        if heard.problem.is_some() {
            self.set_problem(heard.problem);
        }
        self.absorb(thread, changes);
        super::dialogs::requests_changed(self);
        if heard.learned {
            self.refresh();
            super::dialogs::session_ready(self);
            super::dialogs::goal_changed(self);
        } else if heard.remote {
            self.refresh_remote();
        }
        if let Some(stderr) = heard.ended {
            self.launcher.acp_ended(self, &stderr);
        }
        self.codex_remote.move_if_idle(self);
    }

    /// The message the driver took for `turn` went out with `checkpoint` taken before it, or did not: the agent
    /// refused it, or the turn or the session ended before it went out. A message that went out before is left alone.
    /// A message of an agent that gives prompts no id keeps the app's own, which the checkpoint is kept under (I6).
    fn went_out(&self, turn: TurnId, sent: Result<Option<String>, Explained>, checkpoint: Option<Checkpoint>) {
        let Some(message) = self.state.borrow_mut().take_handed(turn) else {
            return;
        };
        let app_id = message
            .message_id
            .clone()
            .filter(|_| super::actions::app_ids(&self.agent));
        if sent.is_err() {
            self.launcher.not_sent(self, &message);
        }
        self.state.borrow_mut().delivering(&message);
        self.delivered(&message.text, sent.map(|id| id.or(app_id)), checkpoint);
    }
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
        tab.hear(signal, path, &mut heard);
    }
    match own.kind() {
        PathKind::Claude | PathKind::Replay => tab.take_claude(heard, batch.thread, &batch.changes),
        _ => tab.take_other(heard, batch.thread, &batch.changes),
    }
}
