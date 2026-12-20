//! The calls every session takes, which the driver makes without asking which path it drives. What a path cannot
//! do is said as an error in plain words, never guessed at.

use std::any::Any;
use std::sync::Arc;
use std::time::Duration;

use ide_thread::{Answer, Capabilities, PermissionRequest, Thread, Update, UserMessage};
use serde_json::Value;

use crate::acceptance::Acceptance;
use crate::answer::{Choice, PermissionAnswer, PlanAnswer};
use crate::error::AgentError;

/// Hears how a call that goes on in the background ended, on another thread.
pub type Done = Box<dyn FnOnce(Result<(), AgentError>) + Send>;

/// What became of a message [`AgentSession::join`] sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Joined {
    /// The agent has it, with its id of the message where the path gives one.
    Taken(Option<String>),
    /// The agent may still refuse it, and the session then sends it again; [`AgentSession::holds`] tells by this key.
    Held(String),
}

/// The calls of [`AgentSession`] every path built on a [`Core`](crate::Core) answers alike, written into its
/// `impl AgentSession`: the thread and its end from the core at the field path given, and with `settings`, the mode
/// and setting switches of the session's own `set_mode` and `set_option`, whose error is a [`Failure`](crate::Failure).
#[macro_export]
macro_rules! core_calls {
    ($($core:ident).+) => {
        fn thread(&self) -> ::std::sync::Arc<::ide_thread::Thread> {
            self.$($core).+.snapshot()
        }

        fn is_ended(&self) -> bool {
            self.$($core).+.is_ended()
        }

        fn tell(&self, updates: ::std::vec::Vec<::ide_thread::Update>) {
            self.$($core).+.apply(updates);
        }
    };
    ($($core:ident).+, settings) => {
        $crate::core_calls!($($core).+);

        fn set_mode(&self, mode: &str) -> ::std::result::Result<(), $crate::AgentError> {
            Self::set_mode(self, mode).map_err(|e| $crate::AgentError::explained(&e))
        }

        fn set_option(&self, option: &str, value: &str) -> ::std::result::Result<(), $crate::AgentError> {
            Self::set_option(self, option, value).map_err(|e| $crate::AgentError::explained(&e))
        }
    };
}

/// The reading calls every path's session offers besides [`AgentSession`], written into its own `impl`: the thread
/// from the core at the field path given, and the capabilities from the state's field `$caps` of type `$ty`.
#[macro_export]
macro_rules! core_facade {
    ($($core:ident).+, $caps:ident: $ty:ty) => {
        /// A copy of the thread as it is now; entries are shared, not copied.
        pub fn snapshot(&self) -> ::ide_thread::Thread {
            ::ide_thread::Thread::clone(&self.$($core).+.state().thread)
        }

        /// Reads the thread without copying it.
        pub fn with_thread<R>(&self, read: impl FnOnce(&::ide_thread::Thread) -> R) -> R {
            self.$($core).+.with_thread(read)
        }

        /// What the agent, its account and the session offer.
        pub fn capabilities(&self) -> $ty {
            self.$($core).+.state().$caps.clone()
        }
    };
}

/// A running session on one of the paths: send, stop, answer, read the thread. Clones of a session share it; the
/// calls only queue work or take a short lock, so the main thread never waits for the agent.
pub trait AgentSession: Any {
    /// The thread as it is now, shared with the session, which copies it before its next change.
    fn thread(&self) -> Arc<Thread>;

    /// Whether the session is open and takes prompts.
    fn is_ready(&self) -> bool;

    /// Whether the agent's process has ended.
    fn is_ended(&self) -> bool;

    /// Whether a turn runs that the thread's status does not show yet, as on a path that sets the status from its
    /// turn's own copy of the thread.
    fn busy(&self) -> bool {
        false
    }

    /// Sends `message`: it starts a turn, or goes into the one that runs where the path can; the agent's id for the
    /// message, where the path gives one.
    fn submit(&self, message: UserMessage) -> Result<Option<String>, AgentError>;

    /// Sends `message` as [`AgentSession::submit`] does, telling whether the agent has taken it yet.
    fn join(&self, message: UserMessage) -> Result<Joined, AgentError> {
        self.submit(message).map(Joined::Taken)
    }

    /// Whether the agent has not taken the message `key` of [`Joined::Held`] yet; the session reports a change once
    /// it has. One the session ended with stays held.
    fn holds(&self, _key: &str) -> bool {
        false
    }

    /// The key of the prompt the last of the sending calls handed to the agent, by which [`AgentSession::acceptance`]
    /// tells of it; `None` on a path whose agent gives no sign.
    fn handed(&self) -> Option<String> {
        None
    }

    /// What the agent showed of the prompt `key`, as its path tells it (E474); the session reports a change with it.
    fn acceptance(&self, _key: &str) -> Acceptance {
        Acceptance::Open
    }

    /// A new id for a prompt, which [`UserMessage::go_as`] gives it and the agent keeps in its own record, so the
    /// record tells later whether the prompt arrived; `None` on a path without one.
    fn prompt_id(&self) -> Option<String> {
        None
    }

    /// Whether a prompt can carry a schema for its answer, as the factory's reviews need for their verdicts (C63).
    fn takes_schema(&self) -> bool {
        false
    }

    /// Starts a turn with `message` whose final answer follows the JSON schema `schema`.
    fn submit_with_schema(&self, _message: UserMessage, _schema: Value) -> Result<(), AgentError> {
        Err(AgentError::unsupported("schema for its answer"))
    }

    /// Stops the running turn; background work goes on. Where the agent refuses, the session tells it as a failure.
    fn cancel(&self);

    /// Applies `updates` to the thread beside what the agent does, as a notice the app adds; also after the end. A path
    /// that shows none of the app's own leaves them out.
    fn tell(&self, _updates: Vec<Update>) {}

    /// Ends the session and its process, which gets `grace` to end on its own before the supervisor's signals.
    fn stop(&self, grace: Duration);

    /// Answers the permission request `request`; a path that only takes one of the request's options takes
    /// allowing once or refusing.
    fn answer_permission(&self, request: &PermissionRequest, answer: PermissionAnswer) -> Result<(), AgentError> {
        let choice = answer.choice(request)?;
        self.answer_option(&request.request_id, choice)
    }

    /// Answers the request `request` with one of its options, or dismisses it.
    fn answer_option(&self, _request: &str, _choice: Choice) -> Result<(), AgentError> {
        Err(AgentError::unsupported("answer by the request's options"))
    }

    fn answer_questions(&self, _request: &str, _answers: Vec<Answer>) -> Result<(), AgentError> {
        Err(AgentError::unsupported("answers to questions"))
    }

    fn answer_plan(&self, _request: &str, _answer: PlanAnswer) -> Result<(), AgentError> {
        Err(AgentError::unsupported("plans"))
    }

    /// Stops the background task or subagent `task`; false where the path cannot or the task or session has ended.
    /// Where the agent refuses later, the session tells it as a failure.
    fn stop_task(&self, _task: &str) -> bool {
        false
    }

    /// Switches the model of the running session, where the path can do that without starting again. Where the
    /// agent refuses later, the session tells it as a failure.
    fn set_model(&self, _model: &str) -> Result<(), AgentError> {
        Err(AgentError::unsupported("switch of the model"))
    }

    /// The modes and settings the session lets the user choose, as an ACP agent's; `None` where the path has its
    /// own, as Claude has.
    fn settings(&self) -> Option<Capabilities> {
        None
    }

    /// Switches the session to the mode `mode` of its settings.
    fn set_mode(&self, _mode: &str) -> Result<(), AgentError> {
        Err(AgentError::unsupported("modes"))
    }

    /// Sets the setting `option` of its settings to `value`.
    fn set_option(&self, _option: &str, _value: &str) -> Result<(), AgentError> {
        Err(AgentError::unsupported("settings"))
    }

    /// Reads messages, waiting requests and usage from the agent again and hands the outcome to `done` on another
    /// thread; false where the path's stream cannot break off.
    fn resync(&self, _done: Done) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use ide_thread::{PermissionOption, RequestState, ThreadId};

    use super::*;
    use crate::error::ErrorKind;

    /// A path that offers only the calls every session must take, and takes answers by option.
    struct Plain {
        thread: Arc<Thread>,
        options: Mutex<Vec<(String, Choice)>>,
    }

    impl AgentSession for Plain {
        fn thread(&self) -> Arc<Thread> {
            Arc::clone(&self.thread)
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
        fn answer_option(&self, request: &str, choice: Choice) -> Result<(), AgentError> {
            self.options
                .lock()
                .expect("the answers")
                .push((request.to_string(), choice));
            Ok(())
        }
    }

    /// The defaults alone, which answer by option too.
    struct Bare(Arc<Thread>);

    impl AgentSession for Bare {
        fn thread(&self) -> Arc<Thread> {
            Arc::clone(&self.0)
        }
        fn is_ready(&self) -> bool {
            false
        }
        fn is_ended(&self) -> bool {
            true
        }
        fn submit(&self, _message: UserMessage) -> Result<Option<String>, AgentError> {
            Err(AgentError::new(ErrorKind::Busy, "busy"))
        }
        fn cancel(&self) {}
        fn stop(&self, _grace: Duration) {}
    }

    fn thread() -> Arc<Thread> {
        Arc::new(Thread::new(ThreadId::new(), "acp", std::path::Path::new("/p")))
    }

    fn request(options: Vec<PermissionOption>) -> PermissionRequest {
        PermissionRequest {
            request_id: "r1".into(),
            tool_call: None,
            tool_name: "Bash".into(),
            title: None,
            description: None,
            reason: None,
            blocked_path: None,
            input: Value::Null,
            options,
            default_to_no: false,
            state: RequestState::Pending,
            answered_by: None,
        }
    }

    #[test]
    fn a_permission_answer_goes_out_as_the_option_it_picks() {
        let session = Plain {
            thread: thread(),
            options: Mutex::new(Vec::new()),
        };
        let asked = request(vec![PermissionOption::Deny, PermissionOption::AllowOnce]);
        assert_eq!(session.answer_permission(&asked, PermissionAnswer::allow()), Ok(()));
        let refused = PermissionAnswer::Deny {
            message: "no".into(),
            interrupt: false,
        };
        assert_eq!(session.answer_permission(&asked, refused), Ok(()));
        assert_eq!(
            *session.options.lock().expect("the answers"),
            [
                ("r1".to_string(), Choice::Option(1)),
                ("r1".to_string(), Choice::Option(0))
            ]
        );
        assert!(
            session
                .answer_permission(&request(Vec::new()), PermissionAnswer::allow())
                .is_err(),
            "nothing to allow once with"
        );
        assert!(
            Arc::ptr_eq(&session.thread(), &session.thread),
            "the thread is shared, not copied"
        );
    }

    #[test]
    fn what_a_path_does_not_offer_is_refused_in_words() {
        let session = Bare(thread());
        assert!(!session.busy() && !session.takes_schema());
        assert!(session.handed().is_none() && session.prompt_id().is_none());
        assert_eq!(
            session.acceptance("p"),
            Acceptance::Open,
            "no sign is never an acceptance"
        );
        assert!(!session.is_ready() && session.is_ended());
        assert_eq!(
            session.submit_with_schema(UserMessage::default(), Value::Null),
            Err(AgentError::unsupported("schema for its answer"))
        );
        assert_eq!(
            session.answer_permission(&request(vec![PermissionOption::AllowOnce]), PermissionAnswer::allow()),
            Err(AgentError::unsupported("answer by the request's options"))
        );
        assert_eq!(
            session.answer_questions("q1", Vec::new()),
            Err(AgentError::unsupported("answers to questions"))
        );
        assert_eq!(
            session.answer_plan("p1", PlanAnswer::Approve),
            Err(AgentError::unsupported("plans"))
        );
        assert!(!session.stop_task("task-1"));
        assert_eq!(
            session.set_model("opus"),
            Err(AgentError::unsupported("switch of the model"))
        );
        assert_eq!(session.settings(), None);
        assert_eq!(session.set_mode("plan"), Err(AgentError::unsupported("modes")));
        assert_eq!(
            session.set_option("effort", "high"),
            Err(AgentError::unsupported("settings"))
        );
        assert!(
            !session.resync(Box::new(|_| {})),
            "a stream that cannot break off has nothing to read again"
        );
        assert!(session.submit(UserMessage::default()).is_err_and(|e| e.is_busy()));
        session.cancel();
        session.stop(Duration::ZERO);
    }
}
