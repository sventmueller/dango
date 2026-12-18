//! What a view asks of a session's driver as data instead of a call on the object (E291): a [`Command`] goes in,
//! a [`Reply`] comes out, so the same requests can later cross the socket to the server (docs/phase-22.md). What
//! hands out objects that live in this process, such as a [`crate::Handle`], stays a call on the [`Driver`].

use ide_agent_core::{AgentError, PermissionAnswer, PlanAnswer};
use ide_thread::{Answer, Capabilities, Thread, ThreadPatch, UserMessage};
use serde::{Deserialize, Serialize};

use crate::{AnswerError, Batch, Delivery, Driver, FeedMark, Offer, PathKind, Prompt, SendError, SubscriberId, TurnId};

/// A request to a session's driver, carrying everything it needs by value.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Command {
    /// The flags a view polls together, answered with [`Reply::State`].
    State,
    /// A new feed, unless the session has ended; answered with [`Reply::Subscribed`].
    Subscribe,
    /// Empties the feed of the subscriber; answered with [`Reply::Batch`].
    Take(SubscriberId),
    /// Empties the feed of the subscriber for a copy of the thread in another process; answered with
    /// [`Reply::Delta`].
    TakeDelta(SubscriberId),
    /// Ends the feed of the subscriber; answered with [`Reply::Done`].
    Unsubscribe(SubscriberId),
    /// The subscriber of the caller's key, a new one unless the key has one, so asking again after a lost answer adds
    /// none (E428); answered with [`Reply::Subscribed`].
    SubscribeAs(String),
    /// [`Command::TakeDelta`] with where the batch stands in the feed; answered with [`Reply::Marked`].
    TakeMarked(SubscriberId),
    /// The whole thread with the control events that wait, for a copy that missed a batch (E427); answered with
    /// [`Reply::Marked`].
    TakeWhole(SubscriberId),
    /// Where the prompt of the turn stands; answered with [`Reply::Delivery`].
    Delivery(TurnId),
    /// The thread as of the last flush; answered with [`Reply::Thread`].
    Thread,
    /// What Claude Code offers in the session; answered with [`Reply::Offer`].
    Offer,
    /// The modes and settings of an ACP agent; answered with [`Reply::Settings`].
    Settings,
    /// Switches to the mode of that id; answered with [`Reply::Applied`].
    SetMode(String),
    /// Sets a setting of the session's settings; answered with [`Reply::Applied`].
    SetOption {
        /// The setting's id.
        option: String,
        /// The id of its new value.
        value: String,
    },
    /// Switches the model where the path can while it runs; answered with [`Reply::Applied`].
    SetModel(String),
    /// Queues a prompt; answered with [`Reply::Sent`].
    Send(Prompt),
    /// Hands a prompt to the turn that runs where the agent takes it there, else queues it; answered with
    /// [`Reply::Sent`].
    Join(Prompt),
    /// Hands a message to the turn that runs, at once; answered with [`Reply::Steered`].
    Steer(UserMessage),
    /// Stops the turn that runs; answered with [`Reply::Done`].
    StopTurn,
    /// Stops the subagent or background item of that id; answered with [`Reply::Done`].
    StopTask(String),
    /// Answers a permission request with Claude's edited input and rules to keep; answered with [`Reply::Answered`].
    AnswerPermissionAs {
        /// The agent's id of the request.
        request: String,
        answer: PermissionAnswer,
    },
    /// Answers a permission request with one of its options, or dismisses it with none; answered with
    /// [`Reply::Answered`].
    AnswerOption {
        /// The agent's id of the request.
        request: String,
        /// The index of the option in the request's list.
        option: Option<usize>,
    },
    /// Answers the questions of a request; answered with [`Reply::Answered`].
    AnswerQuestions {
        /// The agent's id of the request.
        request: String,
        answers: Vec<Answer>,
    },
    /// Answers a plan; answered with [`Reply::Answered`].
    AnswerPlan {
        /// The agent's id of the request.
        request: String,
        reply: PlanAnswer,
    },
    /// Allows a permission request once or refuses it; answered with [`Reply::Answered`].
    AnswerPermission {
        /// The agent's id of the request.
        request: String,
        allow: bool,
        /// What the agent reads of a refusal, where the path carries it.
        reason: Option<String>,
    },
    /// Changes or reads the own agent's session; answered with [`Reply::Policy`], `None` on other paths and for the
    /// changes.
    #[cfg(feature = "own-agent")]
    Own(crate::OwnCommand),
}

/// A batch for a copy of the thread in another process: the whole batch after a clearing, else what its changes
/// touched.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Delta {
    Whole(Batch),
    Patch {
        patch: Box<ThreadPatch>,
        changes: Vec<ide_thread::Change>,
        signals: Vec<crate::Signal>,
    },
}

/// A [`Delta`] with where it stands in the session's feed, which [`crate::Mirror::lay`] checks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Marked {
    pub delta: Delta,
    pub mark: FeedMark,
}

impl Marked {
    pub(crate) fn of(batch: Batch, mark: FeedMark) -> Marked {
        Marked {
            delta: Delta::of(batch),
            mark,
        }
    }
}

impl Delta {
    fn of(batch: Batch) -> Delta {
        match batch.thread.patch(&batch.changes) {
            Some(patch) => Delta::Patch {
                patch: Box::new(patch),
                changes: batch.changes,
                signals: batch.signals,
            },
            None => Delta::Whole(batch),
        }
    }

    /// The batch again, laid onto `copy`, the thread as the subscriber's process knows it.
    pub fn into_batch(self, copy: &mut Thread) -> Batch {
        match self {
            Delta::Whole(batch) => {
                *copy = (*batch.thread).clone();
                batch
            }
            Delta::Patch {
                patch,
                changes,
                signals,
            } => {
                copy.apply_patch(*patch);
                Batch {
                    thread: std::sync::Arc::new(copy.clone()),
                    changes,
                    signals,
                }
            }
        }
    }
}

/// The flags of a session a view reads together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionState {
    pub kind: PathKind,
    /// Whether it has ended or is being stopped.
    pub ended: bool,
    /// Whether it takes prompts now.
    pub takes_prompts: bool,
    /// Whether a recording plays instead of an agent.
    pub replay: bool,
}

/// What a session's driver answers to a [`Command`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    /// The session's flags.
    State(SessionState),
    /// The new subscriber, `None` once the session has ended, and the path it takes.
    Subscribed {
        subscriber: Option<SubscriberId>,
        kind: PathKind,
    },
    /// What waited in the feed; `None` for a subscriber the driver does not know.
    Batch(Option<Batch>),
    /// What waited in the feed for a copy of the thread; `None` for a subscriber the driver does not know.
    Delta(Option<Delta>),
    Thread(Box<Thread>),
    /// What Claude Code offers; `None` on the other paths.
    Offer(Option<Offer>),
    /// The modes and settings; `None` on Claude.
    Settings(Option<Capabilities>),
    /// Whether a mode, setting or model took.
    Applied(Result<(), AgentError>),
    /// The turn the prompt begins, or why it was refused.
    Sent(Result<TurnId, SendError>),
    /// The agent's id of the steered message, or why it was refused.
    Steered(Result<Option<String>, SendError>),
    /// Whether the answer reached the request.
    Answered(Result<(), AnswerError>),
    /// What waited in the feed with where it stands; `None` for a subscriber the driver does not know.
    Marked(Option<Box<Marked>>),
    /// Where a prompt stands.
    Delivery(Delivery),
    /// The own agent's policy, where the command read it.
    #[cfg(feature = "own-agent")]
    Policy(Option<ide_agent::Policy>),
    /// The command ran and has nothing to report.
    Done,
}

impl Driver {
    /// Runs `command` on the session and answers it.
    pub fn apply(&mut self, command: Command) -> Reply {
        match command {
            Command::State => Reply::State(self.state()),
            Command::Subscribe => Reply::Subscribed {
                subscriber: (!self.is_stopping()).then(|| self.subscribe()),
                kind: self.kind(),
            },
            Command::Take(subscriber) => Reply::Batch(self.take(subscriber)),
            Command::TakeDelta(subscriber) => Reply::Delta(self.take(subscriber).map(Delta::of)),
            Command::Unsubscribe(subscriber) => {
                self.unsubscribe(subscriber);
                Reply::Done
            }
            Command::SubscribeAs(key) => Reply::Subscribed {
                subscriber: (!self.is_stopping()).then(|| self.subscribe_as(&key)),
                kind: self.kind(),
            },
            Command::TakeMarked(subscriber) => Reply::Marked(self.take_marked(subscriber).map(Box::new)),
            Command::TakeWhole(subscriber) => Reply::Marked(self.take_whole(subscriber).map(Box::new)),
            Command::Delivery(turn) => Reply::Delivery(self.delivery(turn)),
            Command::Thread => Reply::Thread(Box::new(self.thread().clone())),
            Command::Offer => Reply::Offer(self.offer()),
            Command::Settings => Reply::Settings(self.settings()),
            Command::SetMode(mode) => Reply::Applied(self.set_mode(&mode)),
            Command::SetOption { option, value } => Reply::Applied(self.set_option(&option, &value)),
            Command::SetModel(model) => Reply::Applied(self.set_model(&model)),
            Command::Send(prompt) => Reply::Sent(self.send(prompt)),
            Command::Join(prompt) => Reply::Sent(self.join(prompt)),
            Command::Steer(message) => Reply::Steered(self.steer(message)),
            Command::StopTurn => {
                self.stop_turn();
                Reply::Done
            }
            Command::StopTask(task) => {
                self.stop_task(&task);
                Reply::Done
            }
            Command::AnswerPermissionAs { request, answer } => {
                Reply::Answered(self.answer_permission_as(&request, answer))
            }
            Command::AnswerOption { request, option } => Reply::Answered(self.answer_option(&request, option)),
            Command::AnswerQuestions { request, answers } => Reply::Answered(self.answer_questions(&request, answers)),
            Command::AnswerPlan { request, reply } => Reply::Answered(self.answer_plan(&request, reply)),
            Command::AnswerPermission { request, allow, reason } => {
                Reply::Answered(self.answer_permission(&request, allow, reason.as_deref()))
            }
            #[cfg(feature = "own-agent")]
            Command::Own(command) => Reply::Policy(self.own().and_then(|session| command.run(session))),
        }
    }

    fn state(&self) -> SessionState {
        SessionState {
            kind: self.kind(),
            ended: self.is_ended(),
            takes_prompts: self.takes_prompts(),
            replay: self.is_replay(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AgentPath, Launch, Registry, Script, UserChoices, UserRule, Wake};

    fn registry() -> (Registry, crate::SessionId) {
        let wake: std::sync::Arc<dyn Wake> = std::sync::Arc::new(|_: crate::SessionId| {});
        let mut registry = Registry::new(ide_process::Supervisor::new(), wake);
        let launch = Launch::new(
            AgentPath::Scripted(Script::new(Vec::new())),
            std::env::temp_dir(),
            Vec::new(),
            UserChoices::default(),
        );
        let session = registry
            .start(launch, Box::new(UserRule))
            .expect("the scripted session");
        (registry, session)
    }

    #[test]
    fn a_subscriber_takes_the_snapshot_first_and_an_unknown_request_is_refused() {
        let (mut registry, session) = registry();
        let driver = registry.get_mut(session).expect("the driver");
        let Reply::Subscribed {
            subscriber: Some(subscriber),
            kind,
        } = driver.apply(Command::Subscribe)
        else {
            panic!("a running session takes a subscriber");
        };
        let Reply::State(state) = driver.apply(Command::State) else {
            panic!("the state answers with the flags");
        };
        assert_eq!(state.kind, kind);
        assert!(!state.ended && !state.replay);
        let Reply::Batch(Some(batch)) = driver.apply(Command::Take(subscriber)) else {
            panic!("the first batch is the snapshot");
        };
        assert!(batch.is_redraw());
        let answered = driver.apply(Command::AnswerPermission {
            request: "nope".into(),
            allow: true,
            reason: None,
        });
        assert!(matches!(answered, Reply::Answered(Err(AnswerError::NoRequest(_)))));
    }

    #[test]
    fn commands_replies_and_launch_errors_cross_json_unchanged() {
        use ide_thread::{AgentMessage, Change, EntryKind, Field, Lane, ThreadId, Update};

        use crate::{LaunchError, RequestKind, Signal};

        let mut prompt = Prompt::new("explain this");
        prompt.schema = Some(serde_json::json!({"type": "object"}));
        #[cfg(feature = "checkpoints")]
        {
            prompt.buffers = vec![(std::path::PathBuf::from("/w/main.rs"), b"fn main() {}".to_vec())];
        }
        let json = serde_json::to_string(&Command::Send(prompt.clone())).unwrap();
        let Command::Send(back) = serde_json::from_str(&json).unwrap() else {
            panic!("a sent prompt stays one: {json}");
        };
        assert_eq!(back, prompt);

        let mut thread = Thread::new(ThreadId::from("t1"), "claude", "/w");
        let mut changes = thread.apply(Update::Put {
            lane: Lane::Main,
            key: Some("a1".into()),
            at: std::time::SystemTime::now(),
            entry: EntryKind::AgentMessage(AgentMessage {
                markdown: "done".into(),
                streaming: false,
            }),
        });
        changes.push(Change::Header(Field::Status));
        let signals = vec![
            Signal::TurnStarted(TurnId(1)),
            Signal::Waiting {
                request: "r1".into(),
                kind: RequestKind::Permission,
            },
        ];
        let batch = Batch {
            thread: std::sync::Arc::new(thread),
            changes,
            signals,
        };
        // A thread's lookup indexes are maps keyed by entry ids, which only the text form takes back as keys.
        let json = serde_json::to_string(&Reply::Batch(Some(batch.clone()))).unwrap();
        let Reply::Batch(Some(back)) = serde_json::from_str(&json).unwrap() else {
            panic!("a batch stays one: {json}");
        };
        assert_eq!(back.changes, batch.changes);
        assert_eq!(back.signals, batch.signals);
        assert_eq!(back.thread.entries(&Lane::Main), batch.thread.entries(&Lane::Main));
        assert_eq!(back.thread.entry_by_key("a1"), batch.thread.entry_by_key("a1"));

        for error in [
            LaunchError::NotFound("/usr/local/bin/claude".into()),
            LaunchError::Untrusted("trust the folder first".into()),
        ] {
            let back: LaunchError = serde_json::from_str(&serde_json::to_string(&error).unwrap()).unwrap();
            assert_eq!(back, error);
        }
    }
}
