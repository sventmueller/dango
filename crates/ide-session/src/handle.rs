//! A view's handle on a running session for what the driver's calls leave out and only some paths offer: Remote
//! Control, the plan's usage, the context window, a background task's output, the permission mode and the effort, a
//! sign-in, and releasing an idle process. What a path does not offer answers that it cannot, or nothing.

use std::any::Any;

use ide_agent_core::{
    AgentError, AgentSession, ErrorKind, Pairing, RemoteControl, SessionExtras, SharedExtras, UsageWindow,
};
use ide_core::explain::Explained;
use ide_process::ProcessId;

use crate::path::PathKind;

mod remote;

#[cfg(test)]
pub(crate) use remote::Answers;
pub(crate) use remote::Remote;
pub use remote::{HandleCall, HandleLink, HandleReply};
use remote::{outcome, signed_in};

/// A running session; clones share it.
#[derive(Clone)]
pub struct Handle(Inner);

#[derive(Clone)]
enum Inner {
    /// A session of this process, on the path given.
    Local(PathKind, SharedExtras),
    /// One that another process runs.
    Remote(Remote),
}

/// Logs that `what` failed, unless the path does not offer it or the session has ended, which its own end tells.
fn log(what: &str, error: &AgentError) {
    if !matches!(error.kind, ErrorKind::Unsupported | ErrorKind::Closed) {
        ide_core::diag::report(what, error);
    }
}

/// What a call on another path than the one that offers it answers: as if the session had ended, which every client
/// understands.
fn or_gone(error: AgentError, gone: impl FnOnce() -> AgentError) -> AgentError {
    if error.kind == ErrorKind::Unsupported {
        gone()
    } else {
        error
    }
}

impl Handle {
    /// The handle of `session` of this process on the path `kind`; none where the session offers nothing beside driving
    /// it, as the scripted session and a played recording.
    pub(crate) fn of(kind: PathKind, session: &dyn AgentSession) -> Option<Handle> {
        Some(Handle(Inner::Local(kind, session.extras()?)))
    }

    /// The session here, or the way to the process that runs it.
    pub(crate) fn session(&self) -> Result<&dyn SessionExtras, &Remote> {
        match &self.0 {
            Inner::Local(_, session) => Ok(session.as_ref()),
            Inner::Remote(remote) => Err(remote),
        }
    }

    /// The session as its path's own type `S`, for what is written for that path alone; none on another path and where
    /// another process runs it.
    pub(crate) fn local<S: AgentSession>(&self) -> Option<&S> {
        let session: &dyn Any = self.session().ok()?;
        session.downcast_ref()
    }

    /// The way to the process that runs the session, where it is another one.
    pub(crate) fn elsewhere(&self) -> Option<&Remote> {
        self.session().err()
    }

    pub fn kind(&self) -> PathKind {
        match &self.0 {
            Inner::Local(kind, _) => *kind,
            Inner::Remote(remote) => remote.kind,
        }
    }

    /// Whether the session is open and takes prompts.
    pub fn is_ready(&self) -> bool {
        self.session()
            .map_or_else(|remote| remote.flag(HandleCall::IsReady), |session| session.is_ready())
    }

    pub fn is_ended(&self) -> bool {
        self.session()
            .map_or_else(|remote| remote.flag(HandleCall::IsEnded), |session| session.is_ended())
    }

    /// The agent's id of the session, once it has one.
    pub fn session_id(&self) -> Option<String> {
        self.session().map_or_else(
            |remote| remote.text(HandleCall::SessionId),
            |session| session.session_id(),
        )
    }

    pub fn remote_control(&self) -> RemoteControl {
        self.session()
            .map_or_else(Remote::remote_control, |session| session.remote_control())
    }

    /// Connects the session to Remote Control or disconnects it, where the session itself does so.
    pub fn set_remote_control(&self, on: bool) {
        match self.session() {
            Ok(session) => {
                if let Err(error) = session.set_remote_control(on) {
                    log("switching a session's Remote Control", &error);
                }
            }
            Err(remote) => remote.send(HandleCall::SetRemoteControl(on)),
        }
    }

    /// Asks for the plan's usage windows and hands them to `done` on another thread; none where the path cannot tell
    /// them or the answer failed, which the log then has.
    pub fn usage(&self, done: impl FnOnce(Option<Vec<UsageWindow>>) + Send + 'static) {
        match self.session() {
            Ok(session) => session.usage(Box::new(move |usage| {
                done(
                    usage
                        .inspect_err(|error| log("asking for the plan's usage", error))
                        .ok(),
                );
            })),
            Err(remote) => {
                let read = |reply| match reply {
                    Some(HandleReply::Usage(usage)) => usage,
                    _ => None,
                };
                remote.then(HandleCall::Usage, read, done);
            }
        }
    }

    /// Has the session count exactly what fills its context window, which it then keeps on the thread.
    pub fn refresh_context(&self) {
        match self.session() {
            Ok(session) => {
                if let Err(error) = session.refresh_context() {
                    log("counting a session's context window", &error);
                }
            }
            Err(remote) => remote.send(HandleCall::RefreshContext),
        }
    }

    /// Asks for the output of the background task `task` and hands it to `done` on another thread; none where the
    /// path cannot tell it or the answer failed, which the log then has.
    pub fn task_output(&self, task: &str, done: impl FnOnce(Option<String>) + Send + 'static) {
        match self.session() {
            Ok(session) => session.task_output(
                task,
                Box::new(move |output| {
                    done(output.inspect_err(|error| log("reading a task's output", error)).ok());
                }),
            ),
            Err(remote) => {
                let read = |reply| match reply {
                    Some(HandleReply::Text(output)) => output,
                    _ => None,
                };
                remote.then(HandleCall::TaskOutput(task.to_string()), read, done);
            }
        }
    }

    /// Moves the running tool call `call` to the background, where the path can.
    pub fn background(&self, call: &str) {
        match self.session() {
            Ok(session) => {
                if let Err(error) = session.background(call) {
                    log("moving a tool call to the background", &error);
                }
            }
            Err(remote) => remote.send(HandleCall::Background(call.to_string())),
        }
    }

    /// Switches the session's permission mode to `mode`, as the CLI names it; `refused` gets the reason in the user's
    /// words when the session says no.
    pub fn set_permission_mode(&self, mode: &str, refused: impl FnOnce(String) + Send + 'static) {
        let refused = |why: Option<String>| {
            if let Some(why) = why {
                refused(why);
            }
        };
        match self.session() {
            Ok(session) => {
                session.set_permission_mode(mode, Box::new(move |set| refused(set.err().map(|error| error.text))));
            }
            Err(remote) => {
                let read = |reply| match reply {
                    Some(HandleReply::Refused(why)) => Some(why),
                    Some(_) => None,
                    None => Some(crate::words::gone().0),
                };
                remote.then(HandleCall::SetPermissionMode(mode.to_string()), read, refused);
            }
        }
    }

    /// Switches the session's reasoning effort to `level`; the path's words where it cannot while it runs. Where another
    /// process runs the session, that one tells a refusal as the session's failure.
    pub fn set_effort(&self, level: &str) -> Result<(), AgentError> {
        match self.session() {
            Ok(session) => session.set_effort(level),
            Err(remote) => {
                remote.send(HandleCall::SetEffort(level.to_string()));
                Ok(())
            }
        }
    }

    /// Signs in with the agent's method `method`, which the agent runs itself; on another path than ACP, as if the
    /// session had ended.
    pub fn authenticate(&self, method: &str) -> Result<(), AgentError> {
        match self.session() {
            Ok(session) => session
                .authenticate(method)
                .map_err(|error| or_gone(error, not_signed_in)),
            Err(remote) => remote.authenticate(method),
        }
    }

    /// As [`Handle::authenticate`], with the outcome for `done`: at once in this process, from another thread where
    /// the server runs the session, so the main thread never waits for it.
    pub fn authenticate_then(&self, method: &str, done: impl FnOnce(Result<(), AgentError>) + Send + 'static) {
        match self.elsewhere() {
            Some(remote) => remote.then(HandleCall::Authenticate(method.to_string()), signed_in, done),
            None => done(self.authenticate(method)),
        }
    }

    /// Whether the session may be released while it rests and resumed later.
    pub(crate) fn can_park(&self) -> bool {
        self.session().is_ok_and(SessionExtras::can_park)
    }

    /// Whether another process, the server, runs the session.
    pub fn runs_elsewhere(&self) -> bool {
        self.elsewhere().is_some()
    }

    pub fn process_id(&self) -> Option<ProcessId> {
        self.session().ok()?.process_id()
    }

    /// Whether the agent still runs work of its own, such as a command it started; this asks the supervisor or the
    /// server, which may take a moment. A server that does not answer counts as running work.
    pub fn has_process_work(&self) -> bool {
        self.session().map_or_else(
            |remote| remote.call(HandleCall::HasProcessWork) != Some(HandleReply::Flag(false)),
            SessionExtras::has_process_work,
        )
    }

    /// Has the server that runs the session end it if it rests; whether it did. This waits for the server.
    pub fn release(&self) -> bool {
        self.elsewhere().is_some_and(|remote| remote.flag(HandleCall::Release))
    }

    /// Whether the session runs in the shared server Remote Control reaches.
    pub fn shares_remote(&self) -> bool {
        self.session().map_or_else(
            |remote| remote.flag(HandleCall::SharesRemote),
            SessionExtras::shares_remote,
        )
    }

    /// Starts the Mac's shared server with Remote Control on, for a session that joins it once it starts again. This
    /// runs the agent's program, so it runs off the main thread.
    pub fn start_remote(&self) -> Result<(), Explained> {
        match self.session() {
            Ok(session) => session.start_remote().map_err(|error| Explained::of(&error)),
            Err(remote) => remote.start_remote(),
        }
    }

    /// Pairs a phone with the Mac's shared server: the code the user types on it and when it stops working. This
    /// runs the agent's program, so it runs off the main thread.
    pub fn pair_phone(&self) -> Result<Pairing, AgentError> {
        match self.session() {
            Ok(session) => session.pair_phone().map_err(|error| or_gone(error, remote::gone)),
            Err(remote) => remote.pair_phone(),
        }
    }

    /// Turns the shared server's Remote Control off; `failed` gets the reason in the user's words where it stays on,
    /// also where the session shares no server.
    pub fn disable_remote(&self, failed: impl FnOnce(String) + Send + 'static) {
        match self.session() {
            Ok(session) => session.disable_remote(Box::new(|off| {
                if let Err(error) = off {
                    failed(error.text);
                }
            })),
            // The same call would disconnect a session with a Remote Control of its own.
            Err(remote) if !remote.kind.traits().shares_server => failed(crate::words::unavailable().0),
            Err(remote) => remote.then(HandleCall::SetRemoteControl(false), outcome, |off| {
                if let Err(why) = off {
                    failed(why.0);
                }
            }),
        }
    }

    /// The agent's own commands where its path lists them apart from its settings, as OpenCode does, each with what
    /// it does.
    pub fn commands(&self) -> Option<Vec<(String, String)>> {
        self.session().map_or_else(Remote::commands, SessionExtras::commands)
    }

    /// Runs the agent's own command `name` with `text` as a turn; none where the path has no way for commands, so the
    /// command goes to the agent as typed text.
    pub fn run_command(&self, name: &str, text: &str) -> Option<Result<(), Explained>> {
        match self.session() {
            Ok(session) => (session.run_command(name, text)).map(|ran| ran.map_err(|error| Explained::of(&error))),
            Err(remote) => remote.run_command(name, text),
        }
    }

    /// Whether the agent's own commands run through [`Handle::run_command_then`] rather than as typed text.
    pub fn runs_commands(&self) -> bool {
        self.kind().traits().runs_commands
    }

    /// As [`Handle::run_command`], with the outcome for `done`: at once in this process, from another thread where
    /// the server runs the session; none where the path has no way for commands.
    pub fn run_command_then(
        &self,
        name: &str,
        text: &str,
        done: impl FnOnce(Option<Result<(), Explained>>) + Send + 'static,
    ) {
        let Some(remote) = self.elsewhere() else {
            return done(self.run_command(name, text));
        };
        let call = HandleCall::RunCommand {
            name: name.to_string(),
            text: text.to_string(),
        };
        let read = |reply| match reply {
            Some(HandleReply::Ran(ran)) => ran,
            _ => Some(Err(crate::words::gone())),
        };
        remote.then(call, read, done);
    }

    /// Has the agent drop the turn `turn` and every later one from the thread it keeps, as Codex and OpenCode do;
    /// `done` gets the outcome on another thread. False for an agent that keeps no such thread.
    pub fn revert(&self, turn: &str, done: impl FnOnce(Result<(), Explained>) + Send + 'static) -> bool {
        let reverts = self.kind().traits().reverts;
        if reverts {
            match self.session() {
                Ok(session) => {
                    let done = |reverted: Result<(), AgentError>| done(reverted.map_err(|error| Explained::of(&error)));
                    session.revert(turn, Box::new(done));
                }
                Err(remote) => remote.then(HandleCall::Revert(turn.to_string()), outcome, done),
            }
        }
        reverts
    }

    /// Has Claude Code bring the files back to before the prompt `message` from its own file history; `done` gets
    /// the files it changed, or why it could not, on another thread. False on the other paths.
    pub fn rewind_files(
        &self,
        message: &str,
        done: impl FnOnce(Result<Vec<String>, Explained>) + Send + 'static,
    ) -> bool {
        let rewinds = self.kind().traits().rewinds_files;
        if rewinds {
            match self.session() {
                Ok(session) => {
                    let done = |files: Result<_, AgentError>| done(files.map_err(|error| Explained::of(&error)));
                    session.rewind_files(message, Box::new(done));
                }
                Err(remote) => {
                    let read = |reply| match reply {
                        Some(HandleReply::Files(result)) => result,
                        _ => Err(crate::words::gone()),
                    };
                    remote.then(HandleCall::RewindFiles(message.to_string()), read, done);
                }
            }
        }
        rewinds
    }
}

/// What an ACP session that is not there says to a sign-in.
fn not_signed_in() -> AgentError {
    AgentError::explained(&ide_acp::SessionError::Closed)
}

/// What a sign-in says when no session is there to take it.
pub fn no_session_to_sign_in() -> AgentError {
    not_signed_in()
}
