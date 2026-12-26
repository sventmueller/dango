//! What only some paths offer on a running session beside driving it, which a view reaches through a handle: Remote
//! Control, the plan's usage, a background task's output, a sign-in, the agent's own commands and history.

use std::sync::Arc;
use std::time::SystemTime;

use ide_core::json::{As, Readable, Time};
use ide_core::unknown::reads_unknown_as;
use ide_process::ProcessId;
use serde::{Deserialize, Serialize};

use super::{AgentSession, Done};
use crate::error::AgentError;

/// Hears what a call that goes on in the background came to, on another thread.
pub type DoneWith<T> = Box<dyn FnOnce(Result<T, AgentError>) + Send>;

/// The calls beside [`AgentSession`] that only some paths offer. A path writes those it can do; the others say that it
/// cannot, as an error of the kind [`Unsupported`](crate::ErrorKind::Unsupported) or as an answer that offers nothing.
pub trait SessionExtras: AgentSession + Send + Sync {
    /// The agent's id of the session, once it has one.
    fn session_id(&self) -> Option<String> {
        self.thread().session().map(str::to_string)
    }

    fn remote_control(&self) -> RemoteControl {
        RemoteControl::Unavailable
    }

    /// Connects the session itself to Remote Control or disconnects it.
    fn set_remote_control(&self, _on: bool) -> Result<(), AgentError> {
        Err(AgentError::unsupported("Remote Control of its own"))
    }

    /// Whether the session runs in the Mac's shared server, which Remote Control reaches.
    fn shares_remote(&self) -> bool {
        false
    }

    /// Starts the Mac's shared server with Remote Control on, for a session that joins it once it starts again. This
    /// runs the agent's program, so it runs off the main thread.
    fn start_remote(&self) -> Result<(), AgentError> {
        Err(AgentError::unsupported("shared server"))
    }

    /// Turns the shared server's Remote Control off.
    fn disable_remote(&self, done: Done) {
        done(Err(AgentError::unsupported("shared server")));
    }

    /// Pairs a phone with the shared server. This runs the agent's program, so it runs off the main thread.
    fn pair_phone(&self) -> Result<Pairing, AgentError> {
        Err(AgentError::unsupported("phone"))
    }

    /// Asks for the plan's usage windows, none of them where the account has no plan.
    fn usage(&self, done: DoneWith<Vec<UsageWindow>>) {
        done(Err(AgentError::unsupported("question about the plan's usage")));
    }

    /// Has the session count exactly what fills its context window, which it then keeps on the thread.
    fn refresh_context(&self) -> Result<(), AgentError> {
        Err(AgentError::unsupported("count of the context window"))
    }

    /// Asks for the output of the background task `task`.
    fn task_output(&self, _task: &str, done: DoneWith<String>) {
        done(Err(AgentError::unsupported("question about a task's output")));
    }

    /// Moves the running tool call `call` to the background.
    fn background(&self, _call: &str) -> Result<(), AgentError> {
        Err(AgentError::unsupported("move to the background"))
    }

    /// Switches the permission mode to `mode`, as the agent names it.
    fn set_permission_mode(&self, _mode: &str, done: Done) {
        done(Err(AgentError::unsupported("permission mode")));
    }

    /// Switches the reasoning effort of the running session to `level`.
    fn set_effort(&self, _level: &str) -> Result<(), AgentError> {
        Err(AgentError::unsupported("switch of the effort"))
    }

    /// Signs in with the agent's method `method`, which the agent runs itself.
    fn authenticate(&self, _method: &str) -> Result<(), AgentError> {
        Err(AgentError::unsupported("sign-in"))
    }

    /// Whether the session may be released while it rests and resumed later.
    fn can_park(&self) -> bool {
        false
    }

    /// The process that ends with the session once it is released; none on a path that cannot be.
    fn process_id(&self) -> Option<ProcessId> {
        None
    }

    /// Whether the agent still runs work of its own, such as a command it started; this asks the supervisor, which may
    /// take a moment.
    fn has_process_work(&self) -> bool {
        false
    }

    /// The agent's own commands, each with what it does; none on a path that lists them among its settings or not at
    /// all.
    fn commands(&self) -> Option<Vec<(String, String)>> {
        None
    }

    /// Runs the agent's own command `name` with `text` as a turn; none where the path has no way for commands, so the
    /// command goes to the agent as typed text.
    fn run_command(&self, _name: &str, _text: &str) -> Option<Result<(), AgentError>> {
        None
    }

    /// Has the agent drop the turn `turn` and every later one from the thread it keeps.
    fn revert(&self, _turn: &str, done: Done) {
        done(Err(AgentError::unsupported("revert of a turn")));
    }

    /// Has the agent bring the files back to before the prompt `message` from its own history of them; `done` gets the
    /// files it changed.
    fn rewind_files(&self, _message: &str, done: DoneWith<Vec<String>>) {
        done(Err(AgentError::unsupported("rewind of files")));
    }
}

/// The [`SessionExtras`] of a session whose clones share it, written into its `impl AgentSession`.
#[macro_export]
macro_rules! shared_extras {
    () => {
        fn extras(&self) -> ::std::option::Option<$crate::SharedExtras> {
            ::std::option::Option::Some(::std::sync::Arc::new(self.clone()))
        }
    };
}

/// A session's extras, shared with it.
pub type SharedExtras = Arc<dyn SessionExtras>;

/// How a session's Remote Control stands, which reaches the session from a phone.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum RemoteControl {
    /// The agent does not offer it, or has not said yet.
    #[default]
    Unavailable,
    Off,
    Connecting,
    /// Connected; the session's page, or the name the phone shows for the Mac.
    Connected(String),
    /// The connection failed or broke off; why, in the user's words.
    Failed(String),
    /// Another app of the Mac holds its Remote Control, which allows one connection per Mac; why, in the user's
    /// words.
    Taken(String),
}

reads_unknown_as!(RemoteControl, |_| RemoteControl::Unavailable);

/// A phone paired with the Mac's shared server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pairing {
    /// What the user types into the agent's app on the phone.
    pub code: String,
    /// When the code stops working.
    #[serde(with = "As::<Time>")]
    pub expires: SystemTime,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UsageWindow {
    /// The agent's name for it, such as `five_hour`.
    #[serde(rename = "window", alias = "name")]
    pub name: String,
    /// The share used, in percent.
    #[serde(rename = "percent", alias = "utilization")]
    pub utilization: Option<f64>,
    #[serde(default, with = "As::<Readable<Time>>")]
    pub resets_at: Option<SystemTime>,
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use ide_thread::{Thread, ThreadId, Update, UserMessage};

    use super::*;
    use crate::error::ErrorKind;

    /// A path that offers nothing beyond driving it.
    struct Plain(Arc<Thread>);

    impl AgentSession for Plain {
        fn thread(&self) -> Arc<Thread> {
            Arc::clone(&self.0)
        }
        fn is_ready(&self) -> bool {
            true
        }
        fn is_ended(&self) -> bool {
            false
        }
        fn submit(&self, _message: UserMessage) -> Result<Option<String>, AgentError> {
            Ok(None)
        }
        fn cancel(&self) {}
        fn stop(&self, _grace: Duration) {}
    }

    impl SessionExtras for Plain {}

    /// Whether `call` says at once that the path cannot do it.
    fn refuses<T: Send + 'static>(call: impl FnOnce(DoneWith<T>)) -> bool {
        let (tx, rx) = channel();
        call(Box::new(move |result| {
            tx.send(result.err().map(|error| error.kind)).unwrap();
        }));
        rx.try_recv() == Ok(Some(ErrorKind::Unsupported))
    }

    #[test]
    fn a_path_that_leaves_a_call_out_says_that_it_cannot() {
        let mut thread = Thread::new(ThreadId::from("t"), "plain", "/p");
        thread.apply(Update::Session("s-1".into()));
        let plain = Plain(Arc::new(thread));
        let session: &dyn SessionExtras = &plain;
        assert_eq!(session.session_id().as_deref(), Some("s-1"), "the id its thread names");
        assert_eq!(session.remote_control(), RemoteControl::Unavailable);
        assert!(!session.shares_remote() && !session.can_park() && !session.has_process_work());
        assert!(session.process_id().is_none() && session.commands().is_none());
        assert!(session.run_command("init", "").is_none(), "it goes as typed text");
        for (what, refused) in [
            ("Remote Control", session.set_remote_control(true)),
            ("the shared server", session.start_remote()),
            ("a phone", session.pair_phone().map(drop)),
            ("the context", session.refresh_context()),
            ("the background", session.background("call")),
            ("the effort", session.set_effort("high")),
            ("a sign-in", session.authenticate("oauth")),
        ] {
            assert_eq!(
                refused.map_err(|error| error.kind),
                Err(ErrorKind::Unsupported),
                "{what}"
            );
        }
        assert!(refuses(|done| session.disable_remote(done)));
        assert!(refuses(|done| session.usage(done)));
        assert!(refuses(|done| session.task_output("task", done)));
        assert!(refuses(|done| session.set_permission_mode("plan", done)));
        assert!(refuses(|done| session.revert("turn", done)));
        assert!(refuses(|done| session.rewind_files("message", done)));
        assert!(plain.extras().is_none(), "a session offers them only where it says so");
    }

    #[test]
    fn a_remote_control_of_a_newer_version_reads_as_unavailable() {
        let read = |text: &str| serde_json::from_str::<RemoteControl>(text).unwrap();
        assert_eq!(
            read(r#"{"connected":"studio"}"#),
            RemoteControl::Connected("studio".into())
        );
        assert_eq!(read(r#"{"paused":"why"}"#), RemoteControl::Unavailable);
    }
}
