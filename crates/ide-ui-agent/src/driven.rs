//! A session of the registry that an agent tab follows: its own on any path, which it starts there, or one it did
//! not start, such as a work order's (E184). The tab subscribes to the session's feed, whose first batch is the
//! snapshot, hands the user's messages to the driver and answers requests through it. On a session it did not start
//! the registry's owner hears of each such step, and closing the tab ends its feed, never the session; the tab's own
//! session ends with the tab.

use std::rc::Rc;

use ide_core::explain::Explained;
use ide_session::{
    Batch, Command, Driver, Handle, Launch, LaunchError, Offer, PathKind, PermissionAnswer, PlanAnswer, Prompt, Reply,
    SessionId, SessionState, SubscriberId, TurnId,
};
use ide_thread::{Answer, Thread, UserMessage};

/// The registry as an agent tab reaches it, by the session's id; the calls after `end` tell the registry's owner what
/// the user did in a session the tab did not start, which Dango records for its order (E184).
pub trait Sessions {
    /// Runs `command` on `session`; `None` once the registry let the session go.
    fn command(&self, session: SessionId, command: Command) -> Option<Reply>;
    /// Runs `f` with the driver of `session` in this process; false, without running it, once the registry let the
    /// session go. Only for what hands out objects of this process, the handle of a session of the app's own
    /// registry, its idle CLI to release and the self-test's recordings; a session in the server is parked there
    /// (E291).
    fn with_local_driver(&self, session: SessionId, f: &mut dyn FnMut(&mut Driver)) -> bool;
    /// The handle of `session`, for what only some paths do; a registry in another process hands one that reaches
    /// across.
    fn handle(&self, session: SessionId) -> Option<Handle> {
        let mut handle = None;
        self.with_local_driver(session, &mut |driver| handle = driver.handle());
        handle
    }
    /// Runs `then` once the registry can say what it holds, such as after the app found its server at launch.
    fn when_ready(&self, then: Box<dyn FnOnce()>) {
        then();
    }
    /// Whether the registry runs a session the agent knows as `resume`, which a tab coming back joins.
    fn keeps(&self, resume: &str) -> bool {
        let _ = resume;
        false
    }
    /// Whether `session` runs on when the app quits, as the server's sessions do (E287), so quitting need not ask.
    fn outlives_app(&self, session: SessionId) -> bool {
        let _ = session;
        false
    }
    /// Starts the session `launch` describes, whose requests all go to the user.
    fn start(&self, launch: Launch) -> Result<SessionId, LaunchError>;
    /// Ends `session` and lets it go.
    fn end(&self, session: SessionId);
    /// The user wrote a message into `session`, which the driver queued: an intervention.
    fn intervened(&self, session: SessionId) {
        let _ = session;
    }
    /// The user switched the model of `session` to `model`.
    fn model_switched(&self, session: SessionId, model: &str) {
        let _ = (session, model);
    }
    /// The user answered the request `request` of `session` in the agent tab.
    fn answered(&self, session: SessionId, request: &str) {
        let _ = (session, request);
    }
}

/// What an agent tab attaches to: a running session of the registry, the badge that says whom it works for, and the
/// title the tab shows.
pub struct Attach {
    /// The session.
    pub session: SessionId,
    /// The words of the badge over the conversation, such as "Auftrag CSV-Export · Builder".
    pub badge: String,
    /// The tab's title.
    pub title: String,
    /// The registry the session runs in.
    pub sessions: Rc<dyn Sessions>,
}

/// An agent tab's subscription to its session in the registry.
#[derive(Clone)]
pub(crate) struct Driven {
    session: SessionId,
    subscriber: SubscriberId,
    sessions: Rc<dyn Sessions>,
    badge: String,
    /// The path the session takes.
    kind: PathKind,
    /// Whether the tab started the session for the user, so it ends with the tab and nobody logs what happens in it.
    own: bool,
}

impl Driven {
    /// Subscribes to the session `attach` names; `None` when it is gone or has ended.
    pub(crate) fn subscribe(attach: &Attach) -> Option<Driven> {
        let (subscriber, kind) = subscribe(attach.sessions.as_ref(), attach.session)?;
        Some(Driven {
            session: attach.session,
            subscriber,
            sessions: attach.sessions.clone(),
            badge: attach.badge.clone(),
            kind,
            own: false,
        })
    }

    /// Starts the tab's own session `launch` describes in `sessions` and subscribes to it; with the first batch, the
    /// snapshot.
    pub(crate) fn start(sessions: &Rc<dyn Sessions>, launch: Launch) -> Result<(Driven, Option<Batch>), LaunchError> {
        let session = sessions.start(launch)?;
        let Some((subscriber, kind)) = subscribe(sessions.as_ref(), session) else {
            sessions.end(session);
            return Err(LaunchError::Start(String::new()));
        };
        let driven = Driven {
            session,
            subscriber,
            sessions: sessions.clone(),
            badge: String::new(),
            kind,
            own: true,
        };
        let first = driven.take();
        Ok((driven, first))
    }

    /// The session's reply to `command`; `None` once the registry let it go.
    fn command(&self, command: Command) -> Option<Reply> {
        self.sessions.command(self.session, command)
    }

    /// What `f` gives of the session's driver in this process, while the registry holds it; see
    /// [`Sessions::with_local_driver`].
    fn with_local<R>(&self, f: impl FnOnce(&mut Driver) -> R) -> Option<R> {
        let mut f = Some(f);
        let mut out = None;
        self.sessions.with_local_driver(self.session, &mut |driver| {
            if let Some(f) = f.take() {
                out = Some(f(driver));
            }
        });
        out
    }

    /// The session's flags; `None` once it is gone.
    fn state(&self) -> Option<SessionState> {
        match self.command(Command::State) {
            Some(Reply::State(state)) => Some(state),
            _ => None,
        }
    }

    /// The registry's id of the session.
    pub(crate) fn id(&self) -> SessionId {
        self.session
    }

    /// Whether the session runs on when the app quits.
    pub(crate) fn outlives_app(&self) -> bool {
        self.sessions.outlives_app(self.session)
    }

    /// The badge over the conversation.
    pub(crate) fn badge(&self) -> &str {
        &self.badge
    }

    /// Whether the session runs on another path than Claude and has not ended, such as while it opens or waits for
    /// a sign-in.
    pub(crate) fn runs_other_path(&self) -> bool {
        matches!(self.kind, PathKind::Codex | PathKind::OpenCode | PathKind::Acp)
            && self.state().is_some_and(|state| !state.ended)
    }

    /// The path the session takes.
    pub(crate) fn kind(&self) -> PathKind {
        self.kind
    }

    /// What waits in the tab's feed; `None` once the session is gone.
    pub(crate) fn take(&self) -> Option<Batch> {
        match self.command(Command::Take(self.subscriber)) {
            Some(Reply::Batch(batch)) => batch,
            _ => None,
        }
    }

    /// The thread as of the driver's last flush.
    pub(crate) fn snapshot(&self) -> Option<Thread> {
        match self.command(Command::Thread) {
            Some(Reply::Thread(thread)) => Some(*thread),
            _ => None,
        }
    }

    /// Whether the session takes prompts: one the tab did not start until it ended, the tab's own while its agent
    /// runs.
    pub(crate) fn is_live(&self) -> bool {
        self.state()
            .is_some_and(|state| if self.own { state.takes_prompts } else { !state.ended })
    }

    /// Whether a recording plays instead of an agent.
    pub(crate) fn is_replay(&self) -> bool {
        self.state().is_some_and(|state| state.replay)
    }

    /// What Claude Code offers in the session, such as its models.
    pub(crate) fn offer(&self) -> Option<Offer> {
        match self.command(Command::Offer) {
            Some(Reply::Offer(offer)) => offer,
            _ => None,
        }
    }

    /// The session's handle, for what only some paths do.
    pub(crate) fn handle(&self) -> Option<Handle> {
        self.sessions.handle(self.session)
    }

    /// The Claude session behind the driver, while it rests and may be closed and resumed later; one in the server,
    /// which decides itself whether it rests, while it takes prompts.
    pub(crate) fn parkable(&self) -> Option<Handle> {
        if !self.own {
            return None;
        }
        match self.with_local(|driver| driver.parkable()) {
            Some(local) => local,
            None if self.kind == PathKind::Claude && self.is_live() => self.handle().filter(Handle::runs_elsewhere),
            None => None,
        }
    }

    /// The own agent's session behind the driver, for its profiles and settings, wherever the registry runs it.
    #[cfg(feature = "own-agent")]
    pub(crate) fn own_agent(&self) -> Option<OwnAgent> {
        (self.kind == PathKind::Own).then(|| OwnAgent(self.clone()))
    }

    /// The modes and settings the session offers, as an ACP agent's; `None` on Claude.
    pub(crate) fn settings(&self) -> Option<ide_thread::Capabilities> {
        match self.command(Command::Settings) {
            Some(Reply::Settings(settings)) => settings,
            _ => None,
        }
    }

    /// Switches the session to the mode `mode` of its settings.
    pub(crate) fn set_mode(&self, mode: &str) -> Result<(), Explained> {
        applied(self.command(Command::SetMode(mode.to_string())))
    }

    /// Sets the setting `option` of its settings to `value`.
    pub(crate) fn set_option(&self, option: &str, value: &str) -> Result<(), Explained> {
        applied(self.command(Command::SetOption {
            option: option.to_string(),
            value: value.to_string(),
        }))
    }

    /// Hands `message` to the driver's queue, which sends it after the turn that runs.
    pub(crate) fn send(&self, message: UserMessage) -> Result<(), Explained> {
        let prompt = Prompt {
            message,
            ..Prompt::default()
        };
        self.prompt(prompt).map(|_| ())
    }

    /// Hands `prompt` to the driver, which sends it once no turn runs; the turn it begins.
    pub(crate) fn prompt(&self, prompt: Prompt) -> Result<TurnId, Explained> {
        match self.command(Command::Send(prompt)) {
            Some(Reply::Sent(Ok(turn))) => {
                if !self.own {
                    self.sessions.intervened(self.session);
                }
                Ok(turn)
            }
            Some(Reply::Sent(Err(error))) => Err(Explained(error.to_string())),
            _ => Err(gone()),
        }
    }

    /// Hands `message` to the turn that runs, at once; the agent's id of it.
    pub(crate) fn steer(&self, message: UserMessage) -> Result<Option<String>, Explained> {
        match self.command(Command::Steer(message)) {
            Some(Reply::Steered(Ok(id))) => Ok(id),
            Some(Reply::Steered(Err(error))) => Err(Explained(error.to_string())),
            _ => Err(gone()),
        }
    }

    /// Stops the turn that runs; the station's work goes on.
    pub(crate) fn stop_turn(&self) {
        self.command(Command::StopTurn);
    }

    /// Stops the subagent or background item `task`.
    pub(crate) fn stop_task(&self, task: &str) {
        self.command(Command::StopTask(task.to_string()));
    }

    /// Switches the session's model, where the path can while it runs.
    pub(crate) fn set_model(&self, model: &str) {
        match self.command(Command::SetModel(model.to_string())) {
            Some(Reply::Applied(Ok(()))) if !self.own => self.sessions.model_switched(self.session, model),
            Some(Reply::Applied(Err(why))) => ide_core::diag::report("switching the model", why),
            _ => {}
        }
    }

    /// Answers the permission request `request` with the input the user edited and the rules to keep.
    pub(crate) fn answer_permission_as(&self, request: &str, answer: PermissionAnswer) -> Result<(), Explained> {
        let answered = self.command(Command::AnswerPermissionAs {
            request: request.to_string(),
            answer,
        });
        self.after_answer(request, answered)
    }

    /// Answers the permission request `request` with the option at `option` in its list, or dismisses it.
    pub(crate) fn answer_option(&self, request: &str, option: Option<usize>) -> Result<(), Explained> {
        let answered = self.command(Command::AnswerOption {
            request: request.to_string(),
            option,
        });
        self.after_answer(request, answered)
    }

    /// Answers the questions of `request`.
    pub(crate) fn answer_questions(&self, request: &str, answers: Vec<Answer>) -> Result<(), Explained> {
        let answered = self.command(Command::AnswerQuestions {
            request: request.to_string(),
            answers,
        });
        self.after_answer(request, answered)
    }

    /// Answers the plan `request`.
    pub(crate) fn answer_plan(&self, request: &str, reply: PlanAnswer) -> Result<(), Explained> {
        let answered = self.command(Command::AnswerPlan {
            request: request.to_string(),
            reply,
        });
        self.after_answer(request, answered)
    }

    /// Allows the permission request `request` once or refuses it, telling the agent `reason`.
    pub(crate) fn answer_permission(&self, request: &str, allow: bool, reason: Option<&str>) -> Result<(), Explained> {
        let answered = self.command(Command::AnswerPermission {
            request: request.to_string(),
            allow,
            reason: reason.map(str::to_string),
        });
        self.after_answer(request, answered)
    }

    fn after_answer(&self, request: &str, answered: Option<Reply>) -> Result<(), Explained> {
        match answered {
            Some(Reply::Answered(Ok(()))) => {
                if !self.own {
                    self.sessions.answered(self.session, request);
                }
                Ok(())
            }
            Some(Reply::Answered(Err(error))) => Err(Explained(error.to_string())),
            _ => Err(gone()),
        }
    }

    /// Leaves the session: the tab's own ends, one it did not start runs on without the tab's feed.
    pub(crate) fn leave(&self) {
        if self.own {
            self.sessions.end(self.session);
        } else {
            self.command(Command::Unsubscribe(self.subscriber));
        }
    }
}

#[cfg(feature = "selftest")]
impl Driven {
    /// Plays recorded `lines` into the recording the session plays; what they changed, with the thread then, which
    /// the tab takes in itself, so its feed is emptied.
    pub(crate) fn feed(&self, lines: &str) -> (Vec<ide_thread::Change>, Option<std::sync::Arc<Thread>>) {
        self.with_local(|driver| {
            if !driver.is_replay() {
                return (Vec::new(), Some(std::sync::Arc::new(driver.thread().clone())));
            }
            let changes = driver.feed(lines);
            let thread = driver.take(self.subscriber).map(|batch| batch.thread);
            (changes, thread)
        })
        .unwrap_or_default()
    }

    /// Answers the plan `request` of the recording the session plays; what changed, which the tab takes in itself.
    pub(crate) fn replay_plan(&self, request: &str, reply: PlanAnswer) -> Vec<ide_thread::Change> {
        self.with_local(|driver| {
            let changes = driver.replay_plan(request, reply);
            driver.take(self.subscriber);
            changes
        })
        .unwrap_or_default()
    }
}

/// The own agent's session as a tab changes it, through commands to the registry.
#[cfg(feature = "own-agent")]
pub(crate) struct OwnAgent(Driven);

#[cfg(feature = "own-agent")]
impl OwnAgent {
    fn run(&self, command: ide_session::OwnCommand) -> Option<ide_agent::Policy> {
        match self.0.command(Command::Own(command)) {
            Some(Reply::Policy(policy)) => policy,
            _ => None,
        }
    }

    /// Switches the model, with its price and context window as its endpoint lists them.
    pub(crate) fn set_model(&self, model: &str, price: Option<ide_agent::Price>, context: Option<u64>) {
        self.run(ide_session::OwnCommand::SetModel {
            model: model.to_string(),
            price,
            context,
        });
    }

    /// The reasoning effort; the provider's own when `None`.
    pub(crate) fn set_effort(&self, effort: Option<&str>) {
        self.run(ide_session::OwnCommand::SetEffort(effort.map(str::to_string)));
    }

    pub(crate) fn set_profile(&self, profile: ide_agent::Profile) {
        self.run(ide_session::OwnCommand::SetProfile(profile));
    }

    pub(crate) fn set_approval(&self, approval: ide_agent::Approval) {
        self.run(ide_session::OwnCommand::SetApproval(approval));
    }

    /// Switches the thread's sandbox, which holds from the next tool call.
    pub(crate) fn set_sandbox(&self, on: bool) {
        self.run(ide_session::OwnCommand::SetSandbox(on));
    }

    /// The session's policy; `None` once it is gone.
    pub(crate) fn policy(&self) -> Option<ide_agent::Policy> {
        self.run(ide_session::OwnCommand::Policy)
    }
}

/// A new subscriber to `session`, with the path it takes, unless it is gone or has ended.
fn subscribe(sessions: &dyn Sessions, session: SessionId) -> Option<(SubscriberId, PathKind)> {
    match sessions.command(session, Command::Subscribe)? {
        Reply::Subscribed {
            subscriber: Some(subscriber),
            kind,
        } => Some((subscriber, kind)),
        _ => None,
    }
}

/// What came of switching a mode or setting, as the user reads it.
fn applied(reply: Option<Reply>) -> Result<(), Explained> {
    match reply {
        Some(Reply::Applied(Ok(()))) => Ok(()),
        Some(Reply::Applied(Err(error))) => Err(Explained::of(&error)),
        _ => Err(gone()),
    }
}

/// Why a call did not reach the session: it has ended.
pub(crate) fn gone() -> Explained {
    ide_session::words::gone()
}
