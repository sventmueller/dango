//! A handle on a session another process runs, such as the server (E291): each call crosses as a [`HandleCall`]
//! and comes back as a [`HandleReply`]; a reply that does not come counts as the session being gone.

use std::sync::Arc;

use ide_agent_core::{AgentError, ErrorKind, Pairing, RemoteControl, UsageWindow};
use ide_core::explain::Explained;
use ide_core::json::{As, Keep, List, Maybe, Outcome, named_field};
use serde::{Deserialize, Serialize};

use super::Handle;
use crate::offer::OfferedCommand;
use crate::overlay::{ManageCall, ManageReply, PlaceSpec};
use crate::path::PathKind;

named_field!(switched, on);
named_field!(of_task, task);
named_field!(of_tool_call, tool_call);
named_field!(of_mode, mode);
named_field!(of_effort, effort);
named_field!(of_method, method);
named_field!(of_message, message);
named_field!(of_folder, folder);

/// A call on a session's [`Handle`] as data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandleCall {
    IsReady,
    IsEnded,
    SessionId,
    RemoteControl,
    /// Connects the session to Remote Control or disconnects it; for Codex, whose Remote Control is the Mac's shared
    /// server, starts that or switches it off.
    SetRemoteControl(#[serde(with = "switched")] bool),
    Usage,
    RefreshContext,
    TaskOutput(#[serde(with = "of_task")] String),
    Background(#[serde(with = "of_tool_call")] String),
    SetPermissionMode(#[serde(with = "of_mode")] String),
    SetEffort(#[serde(with = "of_effort")] String),
    Authenticate(#[serde(with = "of_method")] String),
    HasProcessWork,
    /// Ends the session if it rests, which the server looks at and does in one step, and says whether it did.
    Release,
    SharesRemote,
    PairPhone,
    Commands,
    RunCommand {
        name: String,
        text: String,
    },
    Revert(#[serde(with = "of_message")] String),
    RewindFiles(#[serde(with = "of_message")] String),
    /// An action command such as `/compact`, which the process that runs the session carries out.
    Act(crate::overlay::ActCall),
    /// The stored Codex threads of a folder, also those begun outside the app.
    CodexThreads(#[serde(with = "of_folder")] std::path::PathBuf),
    /// A call of the overlays' management, built in the process that runs the session.
    Manage {
        place: PlaceSpec,
        call: Box<ManageCall>,
    },
}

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
    Agent(#[serde(with = "As::<Outcome<Keep<()>, Keep<AgentError>>>")] Result<(), AgentError>),
    Pairing(#[serde(with = "As::<Outcome<Keep<Pairing>, Keep<AgentError>>>")] Result<Pairing, AgentError>),
    Outcome(#[serde(with = "As::<Outcome<Keep<()>, Keep<Explained>>>")] Result<(), Explained>),
    Commands(#[serde(with = "As::<Maybe<List<OfferedCommand>>>")] Option<Vec<(String, String)>>),
    Ran(#[serde(with = "As::<Maybe<Outcome<Keep<()>, Keep<Explained>>>>")] Option<Result<(), Explained>>),
    Files(#[serde(with = "As::<Outcome<Keep<Vec<String>>, Keep<Explained>>>")] Result<Vec<String>, Explained>),
    Manage(ManageReply),
    Acted(
        #[serde(with = "As::<Outcome<Keep<crate::overlay::Acted>, Keep<Explained>>>")]
        Result<crate::overlay::Acted, Explained>,
    ),
    /// The threads `thread/list` named, in the form the session list keeps; `None` when Codex could not list them.
    Threads(Option<Vec<serde_json::Value>>),
}

/// The way to the process that runs the session.
pub trait HandleLink: Send + Sync {
    /// Sends `call` and waits for its reply; none once the session is gone or the process does not answer. A link
    /// that must not wait, as on the main thread, answers what only reads from what it kept and sends the rest
    /// without waiting, which then answers none; what changes something goes through `call_then`.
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

    /// Sends `call`, whose answer nobody waits for; the log hears of one that failed or did not come.
    pub(crate) fn send(&self, call: HandleCall) {
        let asked = format!("{call:?}");
        let done = move |reply| {
            let why = match reply {
                Some(HandleReply::Outcome(Err(why))) => why,
                Some(_) => return,
                None => Explained("no answer".into()),
            };
            ide_core::diag::report("a call on a session in another process", format!("{asked}: {why}"));
        };
        self.link.call_then(call, Box::new(done));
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
        outcome(self.link.call(HandleCall::SetRemoteControl(true)))
    }

    pub(crate) fn pair_phone(&self) -> Result<Pairing, AgentError> {
        match self.link.call(HandleCall::PairPhone) {
            Some(HandleReply::Pairing(result)) => result,
            _ => Err(gone()),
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

/// That the session is gone, as [`crate::words::gone`] says it.
pub(crate) fn gone() -> AgentError {
    AgentError::new(ErrorKind::Closed, crate::words::gone().0)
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
    /// Whether it changes nothing of the session or its agent, so running it twice is the same as running it once.
    pub fn reads(&self) -> bool {
        match self {
            HandleCall::IsReady
            | HandleCall::IsEnded
            | HandleCall::SessionId
            | HandleCall::RemoteControl
            | HandleCall::Usage
            | HandleCall::RefreshContext
            | HandleCall::TaskOutput(_)
            | HandleCall::HasProcessWork
            | HandleCall::SharesRemote
            | HandleCall::Commands
            | HandleCall::CodexThreads(_) => true,
            HandleCall::Manage { call, .. } => call.reads(),
            _ => false,
        }
    }
}

#[cfg(test)]
/// A link that answers every call with what it holds.
pub(crate) struct Answers(pub(crate) Option<HandleReply>);

#[cfg(test)]
impl HandleLink for Answers {
    fn call(&self, _: HandleCall) -> Option<HandleReply> {
        self.0.clone()
    }

    fn call_then(&self, _: HandleCall, done: Box<dyn FnOnce(Option<HandleReply>) + Send>) {
        done(self.0.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(!released(None), "no answer");
        assert!(!released(Some(HandleReply::Flag(false))));
        assert!(released(Some(HandleReply::Flag(true))));
    }

    #[test]
    fn a_mode_the_session_refuses_and_a_commands_outcome_reach_whoever_asked() {
        let (tx, rx) = std::sync::mpsc::channel();
        let refuses = Handle::remote(
            PathKind::Claude,
            Arc::new(Answers(Some(HandleReply::Refused("no".into())))),
        );
        let told = tx.clone();
        refuses.set_permission_mode("plan", move |why| drop(told.send(why)));
        assert_eq!(rx.try_recv().as_deref(), Ok("no"));
        let takes = Handle::remote(PathKind::Claude, Arc::new(Answers(Some(HandleReply::Done))));
        takes.set_permission_mode("plan", move |why| drop(tx.send(why)));
        assert!(rx.try_recv().is_err(), "nothing to tell");
        let (tx, rx) = std::sync::mpsc::channel();
        let silent = Handle::remote(PathKind::Claude, Arc::new(Answers(None)));
        silent.set_permission_mode("plan", move |why| drop(tx.send(why)));
        assert_eq!(
            rx.try_recv(),
            Ok(crate::words::gone().0),
            "a switch nobody answered is none"
        );
        let outcome = |reply| {
            let (tx, rx) = std::sync::mpsc::channel();
            let handle = Handle::remote(PathKind::OpenCode, Arc::new(Answers(reply)));
            assert!(handle.runs_commands());
            handle.run_command_then("init", "", move |ran| drop(tx.send(ran)));
            rx.try_recv().expect("an answer at once")
        };
        assert_eq!(outcome(Some(HandleReply::Ran(Some(Ok(()))))), Some(Ok(())));
        assert_eq!(outcome(None), Some(Err(crate::words::gone())));
    }
}
