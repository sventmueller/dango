//! Runs a [`HandleCall`] on its session, in the process that has it.

use ide_agent_core::AgentError;
use ide_core::explain::Explained;

use crate::handle::{Handle, HandleCall, HandleReply};

impl HandleCall {
    /// Runs the call on the session `driver` drives, in the process that runs it, and hands the reply to `done`, at
    /// once or from the thread the agent answers on; none where the session has no handle.
    pub fn run(self, driver: &crate::Driver, done: Box<dyn FnOnce(Option<HandleReply>) + Send>) {
        let Some(handle) = driver.handle() else {
            return done(None);
        };
        let done: Box<dyn FnOnce(HandleReply) + Send> = Box::new(move |reply| done(Some(reply)));
        match self {
            HandleCall::Manage { place, call } => {
                let (thread, env) = (driver.shared_thread(), driver.env().to_vec());
                let manage = crate::manage::serve(&handle, place, thread, env, driver.settings());
                call.run(&*manage, Box::new(move |reply| done(HandleReply::Manage(reply))));
            }
            call => call.run_on(&handle, done),
        }
    }

    fn run_on(self, handle: &Handle, done: Box<dyn FnOnce(HandleReply) + Send>) {
        match self {
            HandleCall::IsReady => done(HandleReply::Flag(handle.is_ready())),
            HandleCall::IsEnded => done(HandleReply::Flag(handle.is_ended())),
            HandleCall::SessionId => done(HandleReply::Text(handle.session_id())),
            HandleCall::RemoteControl => done(HandleReply::RemoteControl(handle.remote_control())),
            HandleCall::SetRemoteControl(on) => {
                switch_remote(handle, on, |switched| done(HandleReply::Outcome(switched)))
            }
            HandleCall::Usage => handle.usage(move |usage| done(HandleReply::Usage(usage))),
            HandleCall::RefreshContext => {
                handle.refresh_context();
                done(HandleReply::Done);
            }
            HandleCall::TaskOutput(task) => handle.task_output(&task, move |output| done(HandleReply::Text(output))),
            HandleCall::Background(call) => {
                handle.background(&call);
                done(HandleReply::Done);
            }
            HandleCall::SetEffort(level) => {
                if let Err(error) = handle.set_effort(&level) {
                    ide_core::diag::report("switching a session's effort", error);
                }
                done(HandleReply::Done);
            }
            HandleCall::Authenticate(method) => done(HandleReply::Agent(handle.authenticate(&method))),
            HandleCall::HasProcessWork => done(HandleReply::Flag(handle.has_process_work())),
            // Only the server's agents, which own the session, end it.
            HandleCall::Release => done(HandleReply::Flag(false)),
            HandleCall::SharesRemote => done(HandleReply::Flag(handle.shares_remote())),
            HandleCall::PairPhone => done(HandleReply::Pairing(handle.pair_phone())),
            HandleCall::Commands => done(HandleReply::Commands(handle.commands())),
            HandleCall::RunCommand { name, text } => {
                done(HandleReply::Ran(handle.run_command(&name, &text)));
            }
            call => run_answered(call, handle, done),
        }
    }
}

/// The calls whose session answers once it is done, or says no, on another thread.
fn run_answered(call: HandleCall, handle: &Handle, done: Box<dyn FnOnce(HandleReply) + Send>) {
    let traits = handle.kind().traits();
    // Another process has the session of a remote handle and answers these itself.
    let ours = !handle.runs_elsewhere();
    match call {
        HandleCall::SetPermissionMode(mode) if traits.mode_on_handle => match handle.session() {
            Ok(session) => {
                let answer = |set: Result<(), AgentError>| match set {
                    Ok(()) => HandleReply::Done,
                    Err(error) => HandleReply::Refused(error.text),
                };
                session.set_permission_mode(&mode, Box::new(move |set| done(answer(set))));
            }
            Err(_) => done(HandleReply::Done),
        },
        HandleCall::Revert(turn) if ours && traits.reverts => {
            handle.revert(&turn, move |result| done(HandleReply::Outcome(result)));
        }
        HandleCall::RewindFiles(message) if ours && traits.rewinds_files => {
            handle.rewind_files(&message, move |result| done(HandleReply::Files(result)));
        }
        HandleCall::Revert(_) | HandleCall::RewindFiles(_) => done(HandleReply::Flag(false)),
        HandleCall::CodexThreads(cwd) if ours && traits.lists_threads => {
            crate::history::listed_threads(handle, &cwd, move |threads| done(HandleReply::Threads(threads)));
        }
        HandleCall::CodexThreads(_) => done(HandleReply::Threads(None)),
        HandleCall::Act(call) => crate::manage::remote_actions::serve(call, handle, done),
        _ => done(HandleReply::Done),
    }
}

/// Switches the Remote Control that reaches the session on or off, in the process that runs it; `done` hears how it
/// went, on another thread where the agent answers later.
fn switch_remote(handle: &Handle, on: bool, done: impl FnOnce(Result<(), Explained>) + Send + 'static) {
    let Ok(session) = handle.session() else {
        return done(Err(crate::words::unavailable()));
    };
    let done = |switched: Result<(), AgentError>| done(switched.map_err(|error| Explained::of(&error)));
    match (handle.kind().traits().shares_server, on) {
        (true, true) => done(session.start_remote()),
        (true, false) => session.disable_remote(Box::new(done)),
        (false, _) => done(session.set_remote_control(on)),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ide_agent_core::{Pairing, RemoteControl, UsageWindow};

    use super::*;
    use crate::handle::Answers;
    use crate::path::PathKind;

    /// What `call` answers where it runs on a session of `kind` that yet another process holds and answers `reply` for.
    fn ran(kind: PathKind, call: HandleCall, reply: Option<HandleReply>) -> HandleReply {
        let (tx, rx) = std::sync::mpsc::channel();
        let handle = Handle::remote(kind, Arc::new(Answers(reply)));
        call.run_on(&handle, Box::new(move |reply| drop(tx.send(reply))));
        rx.try_recv().expect("an answer at once")
    }

    #[test]
    fn a_reply_comes_back_as_the_process_that_runs_the_session_gave_it() {
        let text = || "x".to_owned();
        let window = UsageWindow {
            name: text(),
            utilization: Some(0.5),
            resets_at: None,
        };
        let pairing = Pairing {
            code: text(),
            expires: std::time::UNIX_EPOCH,
        };
        for (call, reply) in [
            (HandleCall::IsReady, HandleReply::Flag(true)),
            (HandleCall::IsEnded, HandleReply::Flag(true)),
            (HandleCall::SharesRemote, HandleReply::Flag(true)),
            (HandleCall::HasProcessWork, HandleReply::Flag(false)),
            (HandleCall::SessionId, HandleReply::Text(Some(text()))),
            (HandleCall::TaskOutput(text()), HandleReply::Text(Some(text()))),
            (
                HandleCall::RemoteControl,
                HandleReply::RemoteControl(RemoteControl::Unavailable),
            ),
            (HandleCall::Usage, HandleReply::Usage(Some(vec![window]))),
            (HandleCall::RefreshContext, HandleReply::Done),
            (HandleCall::Background(text()), HandleReply::Done),
            (HandleCall::SetEffort(text()), HandleReply::Done),
            (HandleCall::Authenticate(text()), HandleReply::Agent(Ok(()))),
            (HandleCall::PairPhone, HandleReply::Pairing(Ok(pairing))),
            (
                HandleCall::Commands,
                HandleReply::Commands(Some(vec![(text(), text())])),
            ),
            (
                HandleCall::RunCommand {
                    name: text(),
                    text: text(),
                },
                HandleReply::Ran(Some(Ok(()))),
            ),
        ] {
            assert_eq!(
                ran(PathKind::OpenCode, call.clone(), Some(reply.clone())),
                reply,
                "{call:?}"
            );
        }
    }

    #[test]
    fn a_session_whose_process_does_not_answer_is_gone() {
        assert_eq!(
            ran(PathKind::Codex, HandleCall::SessionId, None),
            HandleReply::Text(None)
        );
        assert_eq!(ran(PathKind::Codex, HandleCall::Usage, None), HandleReply::Usage(None));
        assert_eq!(
            ran(PathKind::Codex, HandleCall::Commands, None),
            HandleReply::Commands(None)
        );
        assert_eq!(
            ran(PathKind::Codex, HandleCall::RemoteControl, None),
            HandleReply::RemoteControl(RemoteControl::Unavailable)
        );
        assert!(matches!(
            ran(PathKind::Codex, HandleCall::PairPhone, None),
            HandleReply::Pairing(Err(_))
        ));
        assert!(matches!(
            ran(PathKind::Acp, HandleCall::Authenticate("m".into()), None),
            HandleReply::Agent(Err(_))
        ));
        assert_eq!(
            ran(
                PathKind::Codex,
                HandleCall::CodexThreads("/p".into()),
                Some(HandleReply::Done)
            ),
            HandleReply::Threads(None),
            "only the process that has the session lists its threads"
        );
        assert_eq!(
            ran(PathKind::Codex, HandleCall::Release, Some(HandleReply::Flag(true))),
            HandleReply::Flag(false),
            "only the server's agents end a session"
        );
        let gone = Handle::remote(PathKind::Codex, Arc::new(Answers(None)));
        assert_eq!(gone.start_remote(), Err(crate::words::gone()));
        let (tx, rx) = std::sync::mpsc::channel();
        gone.disable_remote(move |why| drop(tx.send(why)));
        assert_eq!(rx.try_recv(), Ok(crate::words::gone().0));
        let claude = Handle::remote(PathKind::Claude, Arc::new(Answers(None)));
        let (tx, rx) = std::sync::mpsc::channel();
        claude.disable_remote(move |why| drop(tx.send(why)));
        assert_eq!(
            rx.try_recv(),
            Ok(crate::words::unavailable().0),
            "only Codex shares a server"
        );
        assert!(!claude.runs_commands());
    }
}
