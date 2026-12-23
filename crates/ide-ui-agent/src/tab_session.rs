//! How an agent tab's session runs: starting it, the events that come from it, and what changes of its status set
//! off.

use crate::tab_ref::TabRef;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use std::time::Duration;

use ide_session::{AgentPath, FailureKind, Launch, LaunchError, UserChoices};
use ide_thread::Thread;
use splat_i18n::tf;

use super::driven::Driven;
use super::source::Problem;
use super::tab::AgentTab;
use ide_ui_common::util::main_soon;

/// The user default that records a Claude session's traffic with the CLI in the log folder (E300), off unless set
/// with `defaults write`.
const RECORD_TRAFFIC: &str = "RecordAgentTraffic";

/// How the tab starts its session: in the app's registry, on its agent's path, and again once its turn ended where
/// something the session only takes at its start changed meanwhile.
pub(crate) struct Launcher {
    sessions: Option<Rc<dyn crate::Sessions>>,
    /// The Claude account the session that started last runs with.
    account: RefCell<String>,
    /// Whether the session starts again as the running turn ends.
    after_turn: Cell<bool>,
}

impl Launcher {
    pub(crate) fn new(sessions: Option<Rc<dyn crate::Sessions>>) -> Launcher {
        Launcher {
            sessions,
            account: RefCell::new(ide_session::accounts::OWN.into()),
            after_turn: Cell::new(false),
        }
    }

    /// The Claude account the tab's session runs with.
    pub(crate) fn account(&self) -> String {
        self.account.borrow().clone()
    }

    pub(crate) fn sessions(&self) -> Option<&Rc<dyn crate::Sessions>> {
        self.sessions.as_ref()
    }

    /// Has the session start again once the running turn ended.
    pub(crate) fn restart_after_turn(&self) {
        self.after_turn.set(true);
    }

    /// The turn of `tab` ended: its session starts again where that waited for it; whether it did.
    pub(crate) fn turn_ended(&self, tab: &AgentTab) -> bool {
        let again = self.after_turn.take();
        if again {
            self.start(tab);
        }
        again
    }
}

impl Launcher {
    /// Looks for the agent's program and the login shell's environment on a worker thread, then starts the session;
    /// in a workspace the user does not trust, without the project's configuration (E16).
    pub(crate) fn start(&self, tab: &AgentTab) {
        tab.parking.undefer();
        if tab.is_driven() {
            return;
        }
        let Some(controller) = tab.controller() else {
            return;
        };
        if let Some(problem) = super::tab_trust::refused(tab, &controller) {
            tab.set_problem(Some(problem));
            return;
        }
        tab.parking.unpark();
        let before = tab.state.borrow_mut().start();
        before.end();
        tab.refresh();
        let cancel = tab.state.borrow().source().starting().unwrap_or_default();
        #[cfg(feature = "own-agent")]
        if tab.identity.agent().is_own() {
            crate::own::start_own(tab, cancel);
            return;
        }
        if tab.identity.agent().is_acp() {
            // The agent may just have been installed from this tab, which the menus of new tabs then offer.
            crate::agents_changed();
            let thread = tab.state.borrow().thread().as_ref().clone();
            tab.launcher.start_acp(tab, thread, cancel);
            return;
        }
        let (transcript, session) = tab
            .state
            .borrow()
            .resume()
            .map_or((None, None), |r| (r.transcript.clone(), Some(r.session.clone())));
        let back = TabRef::of(tab);
        let cwd = tab.cwd().to_path_buf();
        // A remote workspace's session runs on its server, which knows none of this Mac's accounts.
        let chosen = (!crate::remote_transcript::is_remote(&cwd))
            .then(|| crate::host::host().agent_account(ide_session::accounts::Harness::Claude))
            .flatten();
        *tab.launcher.account.borrow_mut() = chosen
            .as_ref()
            .map_or_else(|| ide_session::accounts::OWN.into(), |c| c.account.id.clone());
        let mut thread = tab.snapshot();
        thread.apply_all(super::waiting::hidden(tab.state.borrow().queue()));
        if let Err(why) = ide_ui_common::util::spawn("claude-start", move || {
            let mut env = crate::session_environment(&cwd, Duration::from_secs(15), &cancel);
            if cancel.is_cancelled() {
                return;
            }
            if let Some(chosen) = &chosen
                && let Err(why) = chosen.prepare(&mut env)
            {
                ide_ui_common::diag::report("preparing the folder of an agent's account", why);
            }
            let exe = ide_session::prepare::find_claude(&env);
            let git = crate::checkpoint::Git::find();
            let empty = thread.entries(&ide_thread::Lane::Main).is_empty();
            let thread = match (transcript, session) {
                (Some(path), _) if empty => {
                    let rebuilt = ide_session::history::rebuild(thread.clone(), &path).unwrap_or(thread);
                    ide_core::memory::give_back_soon();
                    rebuilt
                }
                (None, Some(session)) if empty && crate::remote_transcript::is_remote(&cwd) => {
                    ide_session::history::rebuild_remote(thread.clone(), &cwd, &session, Duration::ZERO)
                        .unwrap_or(thread)
                }
                _ => thread,
            };
            main_soon(move || {
                if let Some(tab) = back.get() {
                    tab.launcher.launch(&tab, exe, env, thread, git);
                }
            });
        }) {
            tab.start_failed(Problem::Start(why.0));
        }
    }

    /// Starts the tab's Claude session in the app's registry; a `claude` inside the workspace never runs (E16).
    pub(super) fn launch(
        &self,
        tab: &AgentTab,
        exe: Option<PathBuf>,
        env: Vec<(String, String)>,
        mut thread: Thread,
        git: crate::checkpoint::Git,
    ) {
        thread.apply_all(super::waiting::shown(tab.state.borrow().queue()));
        let Some(exe) = exe.filter(|exe| !ide_process::tool::lies_in(exe, tab.cwd())) else {
            tab.start_failed(Problem::NotFound);
            return;
        };
        let Some(sessions) = self.sessions().cloned() else {
            tab.start_failed(Problem::Start(String::new()));
            return;
        };
        let mut launch = self.claude_launch(tab, exe, env, thread);
        git.hand_to(&mut launch);
        let back = TabRef::of(tab);
        Driven::start_then(&sessions, launch, move |started| {
            let Some(tab) = back.get() else {
                if let Ok((driven, _)) = started {
                    driven.leave();
                }
                return;
            };
            match started {
                Ok((driven, first)) => {
                    tab.launcher.run(&tab, driven.clone());
                    if let Some(first) = first {
                        crate::tab_driven::take_first(&tab, &driven, first);
                    }
                    tab.show_link();
                    crate::sending::send_queued(&tab);
                }
                Err(error) => tab.start_failed(super::tab_trust::asked(&tab, launch_problem(error))),
            }
        });
    }

    /// Runs `driven`, the tab's own session the registry started, on any path; one a start that overtook this one
    /// began ends. The prompts whose outcome stayed unclear are asked after in it under their ids, as after the server
    /// that ran the session before started again (F1).
    pub(super) fn run(&self, tab: &AgentTab, driven: Driven) {
        let claude = driven.kind().traits().claude_code;
        crate::flow::run(tab, driven);
        if claude {
            tab.parking.watch(tab);
        }
    }

    /// The launch of the tab's Claude session with `exe` in `env` on `thread`, as the user's picks, the sandbox
    /// switch, Remote Control, a rewind and the workspace's trust set it.
    fn claude_launch(&self, tab: &AgentTab, exe: PathBuf, env: Vec<(String, String)>, thread: Thread) -> Launch {
        let state = tab.state.borrow();
        let picks = state.picks();
        let (resume, rewind) = match state.fork() {
            Some(super::rewind::Fork {
                session,
                rewind: Some(rewind),
                ..
            }) => (Some(session.clone()), Some(rewind.clone())),
            Some(super::rewind::Fork { rewind: None, .. }) => (None, None),
            None => (
                (thread.session().map(str::to_string)).or_else(|| state.resume().map(|r| r.session.clone())),
                None,
            ),
        };
        let path = AgentPath::Claude {
            program: exe,
            remote_control: state.remote(),
            rewind,
        };
        let choices = UserChoices {
            mode: Some(super::plan_plus::wire(picks.mode()).to_string()),
            sandbox: state.sandbox(),
        };
        let mut launch = Launch::new(path, tab.cwd(), env, choices);
        launch.model = picks.model().map(str::to_string);
        launch.effort = picks.effort().map(str::to_string);
        launch.resume = resume;
        launch.thread = Some(thread);
        launch.trusted = super::tab_trust::trusted(tab);
        launch.record_traffic = objc2_foundation::NSUserDefaults::standardUserDefaults()
            .boolForKey(&ide_ui_common::util::ns(RECORD_TRAFFIC));
        launch
    }

    /// What an ACP session's failure means for the tab; failures of a running session's requests are only logged.
    pub(super) fn acp_problem(&self, tab: &AgentTab, message: String, kind: &FailureKind) -> Option<Problem> {
        let ready = tab.state.borrow().source().is_live();
        let problem = acp_problem_of(tab.identity.agent().name(), ready, message.clone(), kind);
        if problem.is_none() {
            ide_core::diag::report("a request to the agent", &message);
        }
        problem
    }
}

/// What keeps the tab's Claude session from starting, as the registry said.
fn launch_problem(error: LaunchError) -> Problem {
    match error {
        LaunchError::NotFound(_) => Problem::NotFound,
        LaunchError::Start(why) => Problem::Start(why),
        LaunchError::Untrusted(why) => Problem::Untrusted(why),
        #[expect(
            clippy::allow_attributes,
            reason = "only ide-session's feature `orders`, which this crate cannot name, makes it reachable"
        )]
        #[allow(unreachable_patterns, reason = "a work order's launch fails in more ways")]
        other => Problem::Start(other.to_string()),
    }
}

/// What the failure `kind`, in the words `message`, of the ACP agent `name` means for its tab, with `ready` once the
/// session runs; `None` for a failed request of a running session.
fn acp_problem_of(name: &str, ready: bool, message: String, kind: &FailureKind) -> Option<Problem> {
    match kind {
        FailureKind::SignIn(_) => Some(Problem::AcpSignIn),
        FailureKind::Version(v) => Some(Problem::Start(tf(
            "{} spricht die Protokollversion {}, diese App Version 1",
            &[name, &v.to_string()],
        ))),
        _ if !ready => Some(Problem::Start(message)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use ide_session::FailureKind;
    use ide_thread::{BackgroundItem, BackgroundKind, OutputTail, SubagentPatch, TaskStatus, Thread, ThreadId, Update};

    use std::time::SystemTime;

    use super::*;
    use crate::tab::delegates;

    #[test]
    fn a_running_subagent_workflow_or_background_command_keeps_the_session_working_but_housekeeping_does_not() {
        let mut thread = Thread::new(ThreadId::from("t"), "claude", "/work");
        let item = |kind, ambient| BackgroundItem {
            id: format!("{kind:?}"),
            kind,
            label: "work".into(),
            status: TaskStatus::Running,
            started: None,
            ended: None,
            tool_call: None,
            parent: None,
            output: OutputTail::default(),
            is_backgrounded: true,
            ambient,
        };
        for kind in [BackgroundKind::Shell, BackgroundKind::Monitor, BackgroundKind::Workflow] {
            thread.apply(Update::Background(vec![item(kind, false)]));
            assert!(delegates(&thread));
        }
        thread.apply(Update::Background(vec![item(BackgroundKind::Monitor, true)]));
        assert!(!delegates(&thread));
        thread.apply(Update::Background(Vec::new()));
        assert!(!delegates(&thread));
        let mut sub = SubagentPatch::new("toolu_1", SystemTime::UNIX_EPOCH);
        sub.status = Some(TaskStatus::Running);
        thread.apply(Update::Subagent(sub));
        assert!(delegates(&thread));
        let mut done = SubagentPatch::new("toolu_1", SystemTime::UNIX_EPOCH);
        done.status = Some(TaskStatus::Completed);
        thread.apply(Update::Subagent(done));
        assert!(!delegates(&thread));
    }

    #[test]
    fn a_sign_in_or_a_foreign_protocol_stops_the_tab_even_while_running() {
        assert_eq!(
            acp_problem_of("Gemini", true, String::new(), &FailureKind::SignIn(None)),
            Some(Problem::AcpSignIn)
        );
        let Some(Problem::Start(why)) = acp_problem_of("Gemini", true, String::new(), &FailureKind::Version(2)) else {
            panic!("a version mismatch is a start problem");
        };
        assert!(why.contains("Gemini") && why.contains('2'), "{why}");
    }

    #[test]
    fn other_failures_stop_only_a_tab_that_is_still_starting() {
        let boom = || "boom".to_string();
        assert_eq!(
            acp_problem_of("Gemini", false, boom(), &FailureKind::Other),
            Some(Problem::Start("boom".into()))
        );
        assert_eq!(acp_problem_of("Gemini", true, boom(), &FailureKind::Other), None);
        assert_eq!(acp_problem_of("Gemini", true, boom(), &FailureKind::NotFound), None);
    }
}
