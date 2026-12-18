//! A handle on a session another process runs, such as the server (E291): each call crosses as a [`HandleCall`]
//! and comes back as a [`HandleReply`]; a reply that does not come counts as the session being gone.

use std::sync::Arc;

use ide_agent_core::{AgentError, ErrorKind};
use ide_core::explain::Explained;
use serde::{Deserialize, Serialize};

use super::{Handle, Pairing, RemoteControl, UsageWindow};
use crate::launch::PathKind;
use crate::manage::{ManageCall, ManageReply, PlaceSpec};

/// A call on a session's [`Handle`] as data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandleCall {
    IsReady,
    IsEnded,
    SessionId,
    RemoteControl,
    SetRemoteControl(bool),
    Usage,
    RefreshContext,
    TaskOutput(String),
    Background(String),
    SetPermissionMode(String),
    SetEffort(String),
    Authenticate(String),
    HasProcessWork,
    /// Ends the session if it rests, which the server looks at and does in one step, and says whether it did.
    Release,
    SharesRemote,
    StartRemote,
    PairPhone,
    DisableRemote,
    Commands,
    RunCommand {
        name: String,
        text: String,
    },
    Revert(String),
    RewindFiles(String),
    /// An action command such as `/compact`, which the process that runs the session carries out.
    Act(crate::manage::ActCall),
    /// The stored Codex threads of a folder, also those begun outside the app.
    CodexThreads(std::path::PathBuf),
    /// A call of the overlays' management, built in the process that runs the session.
    Manage {
        place: PlaceSpec,
        call: Box<ManageCall>,
    },
}

/// What a [`HandleCall`] answers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandleReply {
    Flag(bool),
    Text(Option<String>),
    RemoteControl(RemoteControl),
    Usage(Option<Vec<UsageWindow>>),
    Done,
    /// The session said no, in the user's words.
    Refused(String),
    Agent(Result<(), AgentError>),
    Pairing(Result<Pairing, AgentError>),
    Outcome(Result<(), Explained>),
    Commands(Option<Vec<(String, String)>>),
    Ran(Option<Result<(), Explained>>),
    Files(Result<Vec<String>, Explained>),
    Manage(ManageReply),
    Acted(crate::manage::Acted),
    /// The threads `thread/list` named, in the form the session list keeps; `None` when Codex could not list them.
    Threads(Option<Vec<serde_json::Value>>),
}

/// The way to the process that runs the session.
pub trait HandleLink: Send + Sync {
    /// Sends `call` and waits for its reply; none once the session is gone or the process does not answer. A link
    /// that must not wait, as on the main thread, answers what only reads from what it kept and sends the rest
    /// without waiting, which then answers none; what changes something goes through `call_then` (E430).
    fn call(&self, call: HandleCall) -> Option<HandleReply>;
    /// Sends `call` and hands its reply to `done` on another thread.
    fn call_then(&self, call: HandleCall, done: Box<dyn FnOnce(Option<HandleReply>) + Send>);
}

/// The other process's session behind a handle.
#[derive(Clone)]
pub(crate) struct Remote {
    pub(crate) kind: PathKind,
    link: Arc<dyn HandleLink>,
}

impl Handle {
    /// A handle on a session of the path `kind` that another process runs, reached through `link`.
    pub fn remote(kind: PathKind, link: Arc<dyn HandleLink>) -> Handle {
        Handle(super::Inner::Remote(Remote { kind, link }))
    }
}

impl Remote {
    pub(crate) fn call(&self, call: HandleCall) -> Option<HandleReply> {
        self.link.call(call)
    }

    pub(crate) fn flag(&self, call: HandleCall) -> bool {
        matches!(self.link.call(call), Some(HandleReply::Flag(true)))
    }

    pub(crate) fn text(&self, call: HandleCall) -> Option<String> {
        match self.link.call(call) {
            Some(HandleReply::Text(text)) => text,
            _ => None,
        }
    }

    pub(crate) fn send(&self, call: HandleCall) {
        self.link.call_then(call, Box::new(drop));
    }

    pub(crate) fn remote_control(&self) -> RemoteControl {
        match self.link.call(HandleCall::RemoteControl) {
            Some(HandleReply::RemoteControl(remote)) => remote,
            _ => RemoteControl::Unavailable,
        }
    }

    pub(crate) fn then<T: 'static>(
        &self,
        call: HandleCall,
        read: impl FnOnce(Option<HandleReply>) -> T + Send + 'static,
        done: impl FnOnce(T) + Send + 'static,
    ) {
        self.link.call_then(call, Box::new(move |reply| done(read(reply))));
    }

    pub(crate) fn authenticate(&self, method: &str) -> Result<(), AgentError> {
        signed_in(self.link.call(HandleCall::Authenticate(method.to_string())))
    }

    pub(crate) fn start_remote(&self) -> Result<(), Explained> {
        match self.link.call(HandleCall::StartRemote) {
            Some(HandleReply::Outcome(result)) => result,
            _ => Err(crate::words::gone()),
        }
    }

    pub(crate) fn pair_phone(&self) -> Result<Pairing, AgentError> {
        match self.link.call(HandleCall::PairPhone) {
            Some(HandleReply::Pairing(result)) => result,
            _ => Err(AgentError::new(ErrorKind::Closed, crate::words::gone().0)),
        }
    }

    pub(crate) fn commands(&self) -> Option<Vec<(String, String)>> {
        match self.link.call(HandleCall::Commands) {
            Some(HandleReply::Commands(commands)) => commands,
            _ => None,
        }
    }

    pub(crate) fn run_command(&self, name: &str, text: &str) -> Option<Result<(), Explained>> {
        let call = HandleCall::RunCommand {
            name: name.to_string(),
            text: text.to_string(),
        };
        match self.link.call(call) {
            Some(HandleReply::Ran(ran)) => ran,
            _ => None,
        }
    }
}

/// The sign-in's outcome a reply carries; one that did not come counts as not signed in.
pub(crate) fn signed_in(reply: Option<HandleReply>) -> Result<(), AgentError> {
    match reply {
        Some(HandleReply::Agent(result)) => result,
        _ => Err(super::not_signed_in()),
    }
}

/// The outcome a reply carries, or that the session is gone.
pub(crate) fn outcome(reply: Option<HandleReply>) -> Result<(), Explained> {
    match reply {
        Some(HandleReply::Outcome(result)) => result,
        _ => Err(crate::words::gone()),
    }
}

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
                handle.set_remote_control(on);
                done(HandleReply::Done);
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
                handle.set_effort(&level);
                done(HandleReply::Done);
            }
            HandleCall::Authenticate(method) => done(HandleReply::Agent(handle.authenticate(&method))),
            HandleCall::HasProcessWork => done(HandleReply::Flag(handle.has_process_work())),
            // Only the server's agents, which own the session, end it.
            HandleCall::Release => done(HandleReply::Flag(false)),
            HandleCall::SharesRemote => done(HandleReply::Flag(handle.shares_remote())),
            HandleCall::StartRemote => done(HandleReply::Outcome(handle.start_remote())),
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
    use super::Inner;
    use ide_core::explain::Explain;
    match (call, handle.inner()) {
        (HandleCall::SetPermissionMode(mode), Inner::Claude(session)) => session
            .set_permission_mode(ide_claude::PermissionMode::from(mode.as_str()))
            .then(move |answer| {
                done(match answer {
                    Ok(_) => HandleReply::Done,
                    Err(error) => HandleReply::Refused(error.explain()),
                });
            }),
        (HandleCall::DisableRemote, Inner::Codex(session)) => match session.disable_remote_control() {
            Ok(reply) => reply.then(move |result| {
                done(match result {
                    Ok(_) => HandleReply::Flag(true),
                    Err(error) => HandleReply::Refused(error.explain()),
                });
            }),
            Err(_) => done(HandleReply::Flag(false)),
        },
        (HandleCall::Revert(turn), Inner::Codex(_) | Inner::OpenCode(_)) => {
            handle.revert(&turn, move |result| done(HandleReply::Outcome(result)));
        }
        (HandleCall::RewindFiles(message), Inner::Claude(_)) => {
            handle.rewind_files(&message, move |result| done(HandleReply::Files(result)));
        }
        (HandleCall::CodexThreads(cwd), Inner::Codex(_)) => {
            crate::history::listed_threads(handle, &cwd, move |threads| done(HandleReply::Threads(threads)));
        }
        (HandleCall::CodexThreads(_), _) => done(HandleReply::Threads(None)),
        (HandleCall::Act(call), _) => crate::manage::remote_actions::serve(call, handle, done),
        (HandleCall::DisableRemote | HandleCall::Revert(_) | HandleCall::RewindFiles(_), _) => {
            done(HandleReply::Flag(false))
        }
        _ => done(HandleReply::Done),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A link that answers every call with what it holds.
    struct Answers(Option<HandleReply>);

    impl HandleLink for Answers {
        fn call(&self, _: HandleCall) -> Option<HandleReply> {
            self.0.clone()
        }

        fn call_then(&self, _: HandleCall, done: Box<dyn FnOnce(Option<HandleReply>) + Send>) {
            done(self.0.clone());
        }
    }

    #[test]
    fn a_session_elsewhere_runs_work_until_its_process_says_it_does_not() {
        let works = |reply| Handle::remote(PathKind::Claude, Arc::new(Answers(reply))).has_process_work();
        assert!(works(None), "no answer must not end the agent");
        assert!(works(Some(HandleReply::Flag(true))));
        assert!(!works(Some(HandleReply::Flag(false))));
    }

    #[test]
    fn a_session_elsewhere_is_released_only_once_its_process_says_so() {
        let released = |reply| Handle::remote(PathKind::Claude, Arc::new(Answers(reply))).release();
        assert!(!released(None), "an older server does not know the call");
        assert!(!released(Some(HandleReply::Flag(false))));
        assert!(released(Some(HandleReply::Flag(true))));
    }
}
