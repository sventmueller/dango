//! What a view asks of a session's driver as data instead of a call on the object (E291): a [`Command`] goes in,
//! a [`Reply`] comes out, so the same requests can later cross the socket to the server (docs/phase-22.md). What
//! hands out objects that live in this process, such as a [`crate::Handle`], stays a call on the [`Driver`].

use ide_agent_core::{AgentError, ErrorKind, PlanAnswer};
use ide_core::json::{As, Keep, Outcome, named_field};
use ide_thread::actor::Actor;
use ide_thread::{Answer, Capabilities, Change, Held, Thread, ThreadPatch, Update, UserMessage};
use serde::{Deserialize, Serialize};

use crate::{
    AnswerError, Batch, Delivery, Driver, FeedAsk, FeedMark, FeedsRead, HandleCall, HandleReply, Offer, OpenedFeed,
    PathKind, PermissionReply, Prompt, SendError, Signal, SubscriberId, TurnId,
};

mod marked;

named_field!(of_key, key);
named_field!(of_feeds, feeds);
named_field!(of_turn, turn);
named_field!(of_mode, mode);
named_field!(of_effort, effort);
named_field!(of_task, task);
named_field!(of_message, message);

/// The model a session goes on with.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PickedModel {
    pub model: String,
    /// Its price as its endpoint lists it, which only the app's own agent counts with.
    #[cfg(feature = "own-agent")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<ide_agent::Price>,
    /// Its context window in tokens as its endpoint lists it, which only the app's own agent counts with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<u64>,
}

impl From<String> for PickedModel {
    fn from(model: String) -> PickedModel {
        PickedModel {
            model,
            ..PickedModel::default()
        }
    }
}

/// A request to a session's driver, carrying everything it needs by value.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Command {
    /// The flags a view polls together, answered with [`Reply::State`].
    State,
    /// A new feed for a view in the driver's own process, unless the session has ended; answered with
    /// [`Reply::Subscribed`]. A view in another process opens its feed with [`Command::Open`].
    #[serde(skip)]
    Subscribe,
    /// Empties such a feed; answered with [`Reply::Batch`].
    #[serde(skip)]
    Take(SubscriberId),
    /// Ends such a feed; answered with [`Reply::Done`].
    #[serde(skip)]
    Unsubscribe(SubscriberId),
    /// The feed of the caller's key with its whole thread, the flags, the offer and the settings (E462): a new feed
    /// unless the key has one, so asking again after a lost answer adds none (E428); answered with [`Reply::Opened`].
    Open(#[serde(with = "of_key")] String),
    /// What waits in several feeds at once, with the flags and, where they changed, the offer and the settings (E462);
    /// answered with [`Reply::Read`].
    Read(#[serde(with = "of_feeds")] Vec<FeedAsk>),
    /// Ends the feed of that generation, as a later driver of the session gives the number to another feed; answered
    /// with [`Reply::Done`].
    Close {
        #[serde(rename = "feed")]
        subscriber: SubscriberId,
        generation: u64,
    },
    /// Where the prompt of the turn stands; answered with [`Reply::Delivery`].
    Delivery(#[serde(with = "of_turn")] TurnId),
    /// The thread as of the last flush; answered with [`Reply::Thread`].
    Thread,
    /// What Claude Code offers in the session; answered with [`Reply::Offer`].
    Offer,
    /// The modes and settings of an ACP agent; answered with [`Reply::Settings`].
    Settings,
    /// Switches to the mode of that id; answered with [`Reply::Applied`].
    SetMode(#[serde(with = "of_mode")] String),
    /// Sets a setting of the session's settings; answered with [`Reply::Applied`].
    SetOption {
        /// The setting's id.
        #[serde(rename = "setting")]
        option: String,
        /// The id of its new value.
        value: String,
    },
    /// Switches the model where the path can while it runs; answered with [`Reply::Applied`].
    SetModel(PickedModel),
    /// Switches the reasoning effort where the path can while it runs, to the provider's own with none; answered with
    /// [`Reply::Applied`].
    SetEffort(#[serde(with = "of_effort")] Option<String>),
    /// Queues a prompt; answered with [`Reply::Sent`].
    Send(Prompt),
    /// Hands a prompt to the turn that runs where the agent takes it there, else queues it; answered with
    /// [`Reply::Sent`].
    Join(Prompt),
    /// Hands a message to the turn that runs, at once; answered with [`Reply::Steered`].
    Steer(#[serde(with = "of_message")] UserMessage),
    /// Stops the turn that runs; answered with [`Reply::Done`].
    StopTurn,
    /// Stops the subagent or background item of that id; answered with [`Reply::Done`].
    StopTask(#[serde(with = "of_task")] String),
    /// Answers a permission request; answered with [`Reply::Answered`].
    AnswerPermission {
        /// The agent's id of the request.
        request: String,
        answer: PermissionReply,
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
        answer: PlanAnswer,
    },
    /// Changes or reads the own agent's session; answered with [`Reply::Policy`] as it is then, `None` on other paths.
    #[cfg(feature = "own-agent")]
    Own(crate::OwnCommand),
}

/// A batch for a copy of the thread in another process: the whole batch after a clearing, else what its changes
/// touched.
#[derive(Debug, Clone)]
pub enum Delta {
    Whole(Batch),
    Patch {
        patch: Box<ThreadPatch>,
        changes: Vec<Change>,
        signals: Vec<Signal>,
    },
}

/// A [`Delta`] with where it stands in the session's feed, which [`crate::Mirror::lay`] checks.
#[derive(Debug, Clone)]
pub struct Marked {
    pub delta: Delta,
    pub mark: FeedMark,
}

impl Marked {
    /// Whether the agent's offer or settings may have changed with this batch: it says so, or a control event that may
    /// have said so was lost (C23).
    pub fn tells_offer(&self) -> bool {
        self.delta.tells_offer() || self.mark.lost_signals > 0
    }
}

impl Delta {
    /// Whether the agent says with this batch that its offer or settings changed.
    pub fn tells_offer(&self) -> bool {
        let signals = match self {
            Delta::Whole(batch) => &batch.signals,
            Delta::Patch { signals, .. } => signals,
        };
        (signals.iter()).any(|signal| matches!(signal, Signal::Ready | Signal::Capabilities))
    }

    /// `batch` for a copy that holds `held`, with only what came after in the texts that grew (E462).
    pub(crate) fn onto(batch: Batch, held: &mut Held) -> Delta {
        let patch = batch.thread.patch_onto(held, &batch.changes);
        Delta::with(batch, patch)
    }

    fn with(batch: Batch, patch: Option<ThreadPatch>) -> Delta {
        match patch {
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
                let laid = copy.apply_patch(*patch);
                Batch {
                    thread: std::sync::Arc::new(copy.clone()),
                    changes: if laid { changes } else { vec![Change::Cleared] },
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
    /// Whether its agent has opened the conversation.
    #[serde(default)]
    pub ready: bool,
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
    #[serde(skip)]
    Subscribed {
        subscriber: Option<SubscriberId>,
        kind: PathKind,
    },
    /// What waited in the feed; `None` for a subscriber the driver does not know.
    #[serde(skip)]
    Batch(Option<Batch>),
    Thread(Box<Thread>),
    /// What Claude Code offers; `None` on the other paths.
    Offer(Option<Offer>),
    /// The modes and settings; `None` on Claude.
    Settings(Option<Capabilities>),
    /// Whether a mode, setting or model took.
    Applied(#[serde(with = "As::<Outcome<Keep<()>, Keep<AgentError>>>")] Result<(), AgentError>),
    /// The turn the prompt begins, or why it was refused.
    Sent(#[serde(with = "As::<Outcome<Keep<TurnId>, Keep<SendError>>>")] Result<TurnId, SendError>),
    /// The agent's id of the steered message, or why it was refused.
    Steered(#[serde(with = "As::<Outcome<Keep<Option<String>>, Keep<SendError>>>")] Result<Option<String>, SendError>),
    /// Whether the answer reached the request.
    Answered(#[serde(with = "As::<Outcome<Keep<()>, Keep<AnswerError>>>")] Result<(), AnswerError>),
    /// What several feeds held, with the flags.
    Read(Box<FeedsRead>),
    /// The feed opened with its first batch; `None` once the session has ended.
    Opened(Option<Box<OpenedFeed>>),
    /// Where a prompt stands.
    Delivery(Delivery),
    /// The own agent's policy; `None` on the other paths.
    #[cfg(feature = "own-agent")]
    Policy(Option<ide_agent::Policy>),
    /// The command ran and has nothing to report.
    Done,
}

impl Command {
    /// Names `actor` as who sent the message it carries, whatever the message says of itself (E485).
    pub fn sent_by(&mut self, actor: &Actor) {
        match self {
            Command::Send(prompt) | Command::Join(prompt) => prompt.message.actor = Some(actor.clone()),
            Command::Steer(message) => message.actor = Some(actor.clone()),
            _ => {}
        }
    }

    /// The call on the handle of a session of the path `kind` that it is there, as Claude switches its mode only once it
    /// answered; [`HandleReply::applied`] makes its reply this command's.
    pub fn on_handle(&self, kind: Option<PathKind>) -> Option<HandleCall> {
        match (self, kind) {
            (Command::SetMode(mode), Some(PathKind::Claude)) => Some(HandleCall::SetPermissionMode(mode.clone())),
            _ => None,
        }
    }

    /// Whether it changes nothing of the session, so running it twice is the same as running it once.
    pub fn reads(&self) -> bool {
        match self {
            Command::State
            | Command::Subscribe
            | Command::Take(_)
            | Command::Read(_)
            | Command::Open(_)
            | Command::Unsubscribe(_)
            | Command::Close { .. }
            | Command::Thread
            | Command::Offer
            | Command::Settings
            | Command::Delivery(_) => true,
            #[cfg(feature = "own-agent")]
            Command::Own(crate::OwnCommand::Policy) => true,
            _ => false,
        }
    }

    /// Whether it stops something or answers what the agent waits for.
    pub fn is_urgent(&self) -> bool {
        matches!(self, Command::StopTurn | Command::StopTask(_)) || self.answers().is_some()
    }

    /// The agent's id of the request it answers.
    fn answers(&self) -> Option<&str> {
        match self {
            Command::AnswerPermission { request, .. }
            | Command::AnswerQuestions { request, .. }
            | Command::AnswerPlan { request, .. } => Some(request),
            _ => None,
        }
    }
}

impl HandleReply {
    /// As the reply to the command that [`Command::on_handle`] made the call of.
    pub fn applied(self) -> Reply {
        Reply::Applied(match self {
            HandleReply::Done => Ok(()),
            HandleReply::Refused(why) => Err(AgentError::new(ErrorKind::Refused, why)),
            _ => Err(AgentError::new(ErrorKind::Closed, crate::words::gone().0)),
        })
    }
}

impl Driver {
    /// Runs `command` of `actor`, whom the thread names with the message sent or the request answered (E485).
    pub fn apply_by(&mut self, mut command: Command, actor: &Actor) -> Reply {
        command.sent_by(actor);
        let request = command.answers().map(str::to_owned);
        let reply = self.apply(command);
        if let (Some(request), Reply::Answered(Ok(()))) = (request, &reply) {
            let actor = actor.clone();
            self.tell(vec![Update::AnsweredBy { request, actor }]);
        }
        reply
    }

    /// Runs `command` on the session and answers it.
    pub fn apply(&mut self, command: Command) -> Reply {
        match command {
            Command::State => Reply::State(self.state()),
            Command::Subscribe => Reply::Subscribed {
                subscriber: (!self.is_stopping()).then(|| self.subscribe()),
                kind: self.kind(),
            },
            Command::Take(subscriber) => Reply::Batch(self.take(subscriber)),
            Command::Unsubscribe(subscriber) => {
                self.unsubscribe(subscriber);
                Reply::Done
            }
            Command::Close { subscriber, generation } => {
                if generation == self.generation() {
                    self.unsubscribe(subscriber);
                }
                Reply::Done
            }
            Command::Read(asks) => Reply::Read(Box::new(self.read(&asks))),
            Command::Open(key) => Reply::Opened(self.open_feed(&key).map(Box::new)),
            Command::Delivery(turn) => Reply::Delivery(self.delivery(turn)),
            Command::Thread => Reply::Thread(Box::new(self.thread().clone())),
            Command::Offer => Reply::Offer(self.offer()),
            Command::Settings => Reply::Settings(self.settings()),
            Command::SetMode(mode) => Reply::Applied(self.set_mode(&mode)),
            Command::SetOption { option, value } => Reply::Applied(self.set_option(&option, &value)),
            Command::SetModel(picked) => Reply::Applied(self.pick_model(&picked)),
            Command::SetEffort(effort) => Reply::Applied(self.set_effort(effort.as_deref())),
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
            Command::AnswerPermission { request, answer } => Reply::Answered(answer.give(self, &request)),
            Command::AnswerQuestions { request, answers } => Reply::Answered(self.answer_questions(&request, answers)),
            Command::AnswerPlan { request, answer } => Reply::Answered(self.answer_plan(&request, answer)),
            #[cfg(feature = "own-agent")]
            Command::Own(command) => Reply::Policy(self.own().map(|session| command.run(session))),
        }
    }

    pub(crate) fn state(&self) -> SessionState {
        SessionState {
            kind: self.kind(),
            ended: self.is_ended(),
            ready: self.is_ready(),
            takes_prompts: self.takes_prompts(),
            replay: self.is_replay(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{AgentPath, Launch, Registry, Script, UserChoices, UserRule, Wake};

    #[test]
    fn a_permission_is_answered_by_one_value() {
        let read = |answer: serde_json::Value| -> PermissionReply { serde_json::from_value(answer).unwrap() };
        assert_eq!(read(json!({"allow": {}})), PermissionReply::allow());
        assert_eq!(
            read(json!({"deny": {"reason": "no"}})),
            PermissionReply::deny(Some("no".into()))
        );
        assert_eq!(read(json!({"option": {"index": 2}})), PermissionReply::Option(2));
        assert_eq!(read(json!("dismiss")), PermissionReply::Dismiss);
        let call = Command::AnswerPermission {
            request: "r".into(),
            answer: PermissionReply::Option(2),
        };
        assert!(call.is_urgent() && !call.reads());
        assert_eq!(
            serde_json::to_value(call).unwrap(),
            json!({"answer_permission": {"request": "r", "answer": {"option": {"index": 2}}}})
        );
    }

    #[test]
    fn a_feed_is_closed_only_by_its_own_generation() {
        let (mut registry, session) = registry();
        let driver = registry.get_mut(session).expect("runs");
        let (first, kept) = (driver.subscribe(), driver.subscribe());
        let generation = driver.generation();
        let close = |generation| Command::Close {
            subscriber: first,
            generation,
        };
        assert!(matches!(driver.apply(close(generation + 1)), Reply::Done));
        assert!(
            driver.take(first).is_some(),
            "the number meant a feed of another driver (E473)"
        );
        assert!(matches!(driver.apply(close(generation)), Reply::Done));
        assert!(driver.take(first).is_none() && driver.take(kept).is_some());
    }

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
    fn claude_switches_its_mode_by_its_handle_whose_reply_is_the_commands() {
        let set = Command::SetMode("plan".into());
        let HandleCall::SetPermissionMode(mode) = set.on_handle(Some(PathKind::Claude)).expect("Claude's") else {
            panic!("the call that answers once the mode is switched");
        };
        assert_eq!(mode, "plan");
        assert!(set.on_handle(Some(PathKind::Codex)).is_none() && set.on_handle(None).is_none());
        assert!(Command::StopTurn.on_handle(Some(PathKind::Claude)).is_none());
        assert!(matches!(HandleReply::Done.applied(), Reply::Applied(Ok(()))));
        let refused = HandleReply::Refused("no such mode".into()).applied();
        assert!(matches!(refused, Reply::Applied(Err(error)) if error.kind == ErrorKind::Refused));
        assert!(matches!(HandleReply::Flag(true).applied(), Reply::Applied(Err(_))));
    }

    #[test]
    fn a_command_is_an_object_of_named_fields_and_the_older_form_reads_too() {
        let steer = Command::Steer(UserMessage {
            text: "no".into(),
            ..UserMessage::default()
        });
        let message = json!({"text": "no", "attachments": [], "message": null});
        let written = json!({"steer": {"message": message.clone()}});
        assert_eq!(serde_json::to_value(&steer).unwrap(), written);
        for form in [
            written,
            json!({"steer": message}),
            json!({"steer": {"message": {"text": "no"}}}),
        ] {
            let read = serde_json::from_value::<Command>(form).unwrap();
            assert!(matches!(read, Command::Steer(message) if message.text == "no"));
        }
        #[cfg(feature = "own-agent")]
        for form in [
            json!({"set_approval": {"approval": "edits"}}),
            json!({"set_approval": "edits"}),
        ] {
            let read = serde_json::from_value::<crate::OwnCommand>(form).unwrap();
            assert!(matches!(
                read,
                crate::OwnCommand::SetApproval(ide_agent::Approval::Edits)
            ));
        }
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
            answer: PermissionReply::allow(),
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
            at: ide_core::json::whole_millis(std::time::SystemTime::now()),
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
        let marked = Marked {
            delta: Delta::Whole(batch.clone()),
            mark: FeedMark::default(),
        };
        let json = serde_json::to_string(&marked).unwrap();
        let back: Marked = serde_json::from_str(&json).unwrap();
        let Delta::Whole(back) = back.delta else {
            panic!("a whole thread stays one: {json}");
        };
        assert!(back.is_redraw(), "a whole thread is drawn anew");
        assert_eq!(back.signals, batch.signals);
        assert_eq!(back.thread.entries(&Lane::Main), batch.thread.entries(&Lane::Main));
        assert_eq!(back.thread.entry_by_key("a1"), batch.thread.entry_by_key("a1"));

        for (command, plain) in [
            (Command::Open("tab".into()), r#"{"open":{"key":"tab"}}"#),
            (Command::SetMode("plan".into()), r#"{"set_mode":{"mode":"plan"}}"#),
            (Command::StopTurn, r#""stop_turn""#),
        ] {
            assert_eq!(serde_json::to_string(&command).unwrap(), plain);
            serde_json::from_str::<Command>(plain).unwrap();
        }
        assert!(
            serde_json::to_string(&Command::Subscribe).is_err(),
            "a feed without a key stays in its process"
        );

        for error in [
            LaunchError::NotFound("/usr/local/bin/claude".into()),
            LaunchError::Untrusted("trust the folder first".into()),
        ] {
            let back: LaunchError = serde_json::from_str(&serde_json::to_string(&error).unwrap()).unwrap();
            assert_eq!(back, error);
        }
    }

    #[test]
    fn a_reply_reads_without_knowing_rust_and_in_the_form_older_versions_wrote() {
        let written = |reply: &Reply| serde_json::to_value(reply).unwrap();
        let refused = Reply::Sent(Err(SendError::Full));
        for (reply, form, derived) in [
            (
                Reply::Sent(Ok(TurnId(3))),
                json!({"sent": {"ok": 3}}),
                json!({"sent": {"Ok": 3}}),
            ),
            (
                refused,
                json!({"sent": {"error": "full"}}),
                json!({"sent": {"Err": "full"}}),
            ),
            (
                Reply::Applied(Ok(())),
                json!({"applied": {"ok": null}}),
                json!({"applied": {"Ok": null}}),
            ),
        ] {
            assert_eq!(written(&reply), form);
            assert_eq!(written(&serde_json::from_value(derived).unwrap()), form);
        }
        let offer = Reply::Offer(Some(Offer {
            commands: vec![("compact".into(), "Shortens the conversation".into())],
            ..Offer::default()
        }));
        let form = json!([{"name": "compact", "description": "Shortens the conversation"}]);
        assert_eq!(written(&offer)["offer"]["commands"], form);
    }

    #[test]
    fn a_value_this_version_does_not_know_costs_an_answer_only_itself() {
        let read = |value: serde_json::Value| serde_json::from_value::<Reply>(value).unwrap();
        let state = json!({"state": {"kind": "hologram", "ended": false, "takes_prompts": true, "replay": false}});
        assert!(matches!(read(state), Reply::State(state) if state.kind == PathKind::Acp && state.takes_prompts));
        let Reply::Sent(Err(error)) = read(json!({"sent": {"error": {"paused": "until noon"}}})) else {
            panic!("a prompt refused for a new reason is still refused");
        };
        assert_eq!(error, SendError::Refused("paused".into()));
        assert!(matches!(
            read(json!({"answered": {"error": "expired"}})),
            Reply::Answered(Err(AnswerError::Path(_)))
        ));
        assert!(matches!(
            read(json!({"delivery": "rerouted"})),
            Reply::Delivery(Delivery::Waiting)
        ));
        let settings = json!([
            {"id": "m", "name": "M", "description": null, "category": "seat", "value": {"dial": 3}},
            {"id": "x", "name": "X", "description": null, "category": "none", "value": {"bool": true}},
        ]);
        let mut caps = serde_json::to_value(Capabilities::default()).unwrap();
        caps["options"] = settings;
        let Reply::Settings(Some(caps)) = read(json!({"settings": caps})) else {
            panic!("the settings stay readable");
        };
        assert_eq!(
            caps.options
                .iter()
                .map(|option| option.current_value())
                .collect::<Vec<_>>(),
            ["", "true"]
        );
    }
}
