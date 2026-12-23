//! A handle on a session another process runs, such as the server (E291): each call crosses as a [`HandleCall`]
//! and comes back as a [`HandleReply`]; a reply that does not come counts as the session being gone.

use std::sync::Arc;

use ide_agent_core::{AgentError, ErrorKind};
use ide_core::explain::Explained;
use ide_core::json::{As, Keep, List, Maybe, Outcome, named_field};
use serde::{Deserialize, Serialize};

use super::{Handle, OfferedCommand, Pairing, RemoteControl, UsageWindow};
use crate::manage::{ManageCall, ManageReply, PlaceSpec};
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
    Act(crate::manage::ActCall),
    /// The stored Codex threads of a folder, also those begun outside the app.
    CodexThreads(#[serde(with = "of_folder")] std::path::PathBuf),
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
    Agent(#[serde(with = "As::<Outcome<Keep<()>, Keep<AgentError>>>")] Result<(), AgentError>),
    Pairing(#[serde(with = "As::<Outcome<Keep<Pairing>, Keep<AgentError>>>")] Result<Pairing, AgentError>),
    Outcome(#[serde(with = "As::<Outcome<Keep<()>, Keep<Explained>>>")] Result<(), Explained>),
    Commands(#[serde(with = "As::<Maybe<List<OfferedCommand>>>")] Option<Vec<(String, String)>>),
    Ran(#[serde(with = "As::<Maybe<Outcome<Keep<()>, Keep<Explained>>>>")] Option<Result<(), Explained>>),
    Files(#[serde(with = "As::<Outcome<Keep<Vec<String>>, Keep<Explained>>>")] Result<Vec<String>, Explained>),
    Manage(ManageReply),
    Acted(
        #[serde(with = "As::<Outcome<Keep<crate::manage::Acted>, Keep<Explained>>>")]
        Result<crate::manage::Acted, Explained>,
    ),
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
        outcome(self.link.call(HandleCall::SetRemoteControl(true)))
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
                handle.switch_remote(on, |switched| done(HandleReply::Outcome(switched)))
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
    let traits = handle.kind().traits();
    // Another process has the session of a remote handle and answers these itself.
    let ours = match handle.inner() {
        Inner::Claude(_) | Inner::Codex(_) | Inner::OpenCode(_) | Inner::Acp(_) => true,
        Inner::Remote(_) => false,
    };
    match call {
        HandleCall::SetPermissionMode(mode) => match handle.inner() {
            Inner::Claude(session) => session
                .set_permission_mode(ide_claude::PermissionMode::from(mode.as_str()))
                .then(move |answer| {
                    done(match answer {
                        Ok(_) => HandleReply::Done,
                        Err(error) => HandleReply::Refused(error.explain()),
                    });
                }),
            Inner::Codex(_) | Inner::OpenCode(_) | Inner::Acp(_) | Inner::Remote(_) => done(HandleReply::Done),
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
        assert!(!released(None), "no answer");
        assert!(!released(Some(HandleReply::Flag(false))));
        assert!(released(Some(HandleReply::Flag(true))));
    }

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
        assert!(gone.disable_remote(move |why| drop(tx.send(why))));
        assert_eq!(rx.try_recv(), Ok(crate::words::gone().0));
        let claude = Handle::remote(PathKind::Claude, Arc::new(Answers(None)));
        assert!(!claude.disable_remote(|_| {}), "only Codex shares a server");
        assert!(!claude.runs_commands());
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
