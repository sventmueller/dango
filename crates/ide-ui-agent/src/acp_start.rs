//! Starting an agent beside Claude in the tab: the launch `ide_session::prepare` finds, its installation when it is
//! missing, its sign-in, and its end.

use ide_session::agents::CLAUDE_ACP;
use ide_session::install::Availability;
use ide_session::{LaunchError, PathKind};
use ide_thread::Thread;
use ide_ui_common::util::main_soon;
use splat_i18n::{t, tf};

use crate::Agent;
use crate::parts::launcher::Launcher;
use crate::source::{Problem, Source};
use crate::tab::AgentTab;
use crate::tab_ref::TabRef;

impl Launcher {
    /// Finds how the agent starts on a thread of its own, then starts it: Codex and OpenCode over their own protocols
    /// where the installed release speaks them, else over ACP.
    pub(crate) fn start_acp(&self, tab: &AgentTab, thread: Thread, cancel: ide_core::Cancel) {
        let back = TabRef::of(tab);
        let cwd = tab.cwd().to_path_buf();
        let agent = tab.identity.agent().clone();
        let trusted = crate::tab_trust::launches_trusted(tab);
        let remote = crate::choices::of(agent.id()).remote;
        let harness = match &agent {
            Agent::Codex => Some(ide_session::accounts::Harness::Codex),
            Agent::Acp(acp) if acp.id() == CLAUDE_ACP => Some(ide_session::accounts::Harness::Claude),
            _ => None,
        };
        // A remote workspace's session runs on its server, which knows none of this Mac's accounts.
        let here = harness.filter(|_| !crate::remote_transcript::is_remote(&cwd));
        let chosen = here.and_then(|harness| crate::host::host().agent_account(harness));
        self.starts_with(here, chosen.as_ref(), thread.rate_limits());
        if let Err(why) = ide_ui_common::util::spawn("acp-start", move || {
            let mut env = crate::environment::session_environment(&cwd, std::time::Duration::from_secs(15), &cancel);
            if cancel.is_cancelled() {
                return;
            }
            if let Some(chosen) = &chosen
                && let Err(why) = chosen.prepare(&mut env)
            {
                ide_ui_common::diag::report("preparing the folder of an agent's account", why);
            }
            let prepared =
                ide_session::prepare::prepare(&agent, &env, &cwd, trusted, remote, &*crate::host::host().mcp_store());
            let git = crate::checkpoint::Git::find();
            main_soon(move || {
                if let Some(tab) = back.get().filter(|_| !cancel.is_cancelled()) {
                    tab.launcher.launch_prepared(&tab, prepared, thread, git, cancel);
                }
            });
        }) {
            tab.start_failed(Problem::Start(why.0));
        }
    }

    /// The agent's id of the session Codex or OpenCode continue for `thread`: the one a rewind cut, else the thread's,
    /// else the one the tab was opened to resume.
    pub(crate) fn sdk_resume(&self, tab: &AgentTab, thread: &Thread) -> Option<String> {
        let state = tab.state.borrow();
        state
            .fork()
            .map(|fork| fork.session.clone())
            .filter(|session| !session.is_empty())
            .or_else(|| thread.session().map(str::to_string))
            .or_else(|| state.resume().map(|r| r.session.clone()))
    }

    /// Starts the agent as `prepared` says for `thread` in the app's registry, or shows what it takes when it found no
    /// launch; in an untrusted workspace without the project's configuration.
    fn launch_prepared(
        &self,
        tab: &AgentTab,
        prepared: Result<ide_session::prepare::Prepared, Option<Availability>>,
        thread: Thread,
        git: crate::checkpoint::Git,
        cancel: ide_core::Cancel,
    ) {
        let mut prepared = match prepared {
            Ok(prepared) => prepared,
            Err(missing) => {
                if tab.identity.agent().acp_agent().is_none() {
                    return;
                }
                let problem = match missing {
                    Some(Availability::Installable(plan)) => Problem::Missing(Some(Box::new(plan))),
                    Some(Availability::Unavailable(why)) => Problem::Start(why),
                    _ => Problem::Missing(None),
                };
                tab.start_failed(problem);
                return;
            }
        };
        let kind = prepared.kind();
        if kind.traits().from_preset {
            let Some(agent) = tab.identity.agent().acp_agent() else {
                return;
            };
            prepared = prepared.sandboxed(&agent, tab.state.borrow().sandbox());
        }
        let resume = self.sdk_resume(tab, &thread);
        let Some(sessions) = self.sessions().cloned() else {
            return tab.start_failed(launch_problem(LaunchError::Start(String::new()), kind));
        };
        let Some(out) = self.goes_out(tab, cancel, tab.state.borrow().sandbox()) else {
            return;
        };
        let mut launch = prepared.launch(resume, thread, crate::tab_trust::launches_trusted(tab));
        launch.choices.sandbox = kind.traits().from_preset && tab.state.borrow().sandbox();
        if tab.identity.agent().id() == CLAUDE_ACP {
            launch.choices.mode = crate::choices::of(CLAUDE_ACP).mode;
        }
        launch.tools = crate::host::host().tool_server(tab.cwd(), tab.thread_id());
        git.hand_to(&mut launch);
        crate::driven::Driven::start_then(&sessions, launch, move |started| {
            let Some((tab, started)) = out.settle(started) else {
                return;
            };
            match started {
                Ok((driven, first)) => {
                    tab.launcher.run(&tab, driven.clone());
                    if let Some(first) = first {
                        crate::feed::take_first(&tab, &driven, first);
                    }
                    tab.show_link();
                }
                Err(error) => tab.start_failed(crate::tab_trust::asked(&tab, launch_problem(error, kind))),
            }
        });
    }

    /// The agent's program ended without the app stopping it: a session that had opened says the agent was ended,
    /// one that had not says it did not start, each with the last line the agent wrote; either offers to start again.
    pub(crate) fn acp_ended(&self, tab: &AgentTab, stderr: &str) {
        let (source, opened) = {
            let mut state = tab.state.borrow_mut();
            let path = state.source().tab_session().map(crate::driven::Driven::kind);
            if !path.is_some_and(|kind| kind.traits().other_program) {
                return;
            }
            // A server's session answers the handle's reads from what it kept, so the thread says it first.
            let opened = state.thread().session().is_some()
                || state
                    .source()
                    .handle()
                    .is_some_and(|handle| handle.session_id().is_some());
            (state.end(), opened)
        };
        source.end();
        tab.set_problem(Some(ended_problem(opened, stderr)));
    }

    /// Signs in with method `index` of the agent: one the agent runs itself goes through the session; one in a
    /// terminal opens a terminal with the command on the pasteboard.
    pub(crate) fn acp_sign_in(&self, tab: &AgentTab, index: usize) {
        let caps = tab.state.borrow().acp_caps().cloned().unwrap_or_default();
        let Some(method) = caps.auth_methods.get(index) else {
            return;
        };
        match &method.terminal {
            None => tab.state.borrow().source().authenticate_then(&method.id, |signed| {
                if let Err(error) = signed {
                    ide_core::diag::report("signing in to an agent", &error);
                }
            }),
            Some(terminal) => {
                let program = match tab.state.borrow().source() {
                    Source::Session(driven) if driven.kind().traits().from_preset => self.launch_program(tab),
                    Source::Idle | Source::Starting(_) => self.launch_program(tab),
                    Source::Session(_) | Source::Driven(_) => None,
                };
                let Some(program) = program else { return };
                let mut parts: Vec<String> = terminal.env.iter().map(|(k, v)| format!("{k}={v}")).collect();
                parts.push(program);
                parts.extend(terminal.args.iter().cloned());
                crate::popup::copy_text(&parts.join(" "));
                if let Some(controller) = tab.controller() {
                    crate::host::host().open_terminal(controller.id(), tab.cwd());
                }
            }
        }
    }

    pub(crate) fn launch_program(&self, tab: &AgentTab) -> Option<String> {
        let agent = tab.identity.agent().acp_agent()?;
        let env = &crate::environment::environment_for(tab.cwd(), std::time::Duration::ZERO)[..];
        ide_session::prepare::acp_program(&agent, env, tab.cwd(), crate::tab_trust::trusted(tab))
            .map(|program| program.display().to_string())
    }
}

/// What a session on the path `kind` that did not start shows: an agent that refuses an untrusted workspace offers to
/// trust it, every other error says what went wrong in the words of the path's own error.
pub(crate) fn launch_problem(error: LaunchError, kind: PathKind) -> Problem {
    match error {
        LaunchError::Untrusted(why) => Problem::Untrusted(why),
        other => Problem::Start(ide_session::prepare::start_problem(kind, other)),
    }
}

/// What an agent whose program ended on its own shows, from the end of its stderr: an exit once its session had
/// `opened`, else a start that failed.
fn ended_problem(opened: bool, stderr: &str) -> Problem {
    let last = stderr
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_string);
    if opened {
        return Problem::Exited(last);
    }
    Problem::Start(last.map_or_else(
        || t("Das Programm hat sich ohne Meldung beendet.").to_string(),
        |why| tf("Das Programm hat sich beim Start beendet: {}", &[&why]),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_that_ends_on_its_own_says_so_with_its_last_words() {
        assert_eq!(
            ended_problem(true, "loading\nthe model crashed\n\n"),
            Problem::Exited(Some("the model crashed".into()))
        );
        assert_eq!(ended_problem(true, "  \n"), Problem::Exited(None));
        assert_eq!(
            ended_problem(false, "error: no API key\n"),
            Problem::Start("Das Programm hat sich beim Start beendet: error: no API key".into())
        );
        assert_eq!(
            ended_problem(false, ""),
            Problem::Start("Das Programm hat sich ohne Meldung beendet.".into())
        );
    }
}
