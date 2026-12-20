//! A session of the registry that an agent tab follows: its own on any path, which it starts there, or one it did
//! not start, such as a work order's (E184). The tab subscribes to the session's feed, whose first batch is the
//! snapshot, hands the user's messages to the driver and answers requests through it. On a session it did not start
//! the registry's owner hears of each such step, and closing the tab ends its feed, never the session; the tab's own
//! session ends with the tab.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use ide_core::explain::Explained;
use ide_session::{
    Batch, Command, Delivery, Driver, Handle, Launch, LaunchError, Offer, PathKind, PermissionAnswer, PermissionReply,
    PlanAnswer, Prompt, Reply, SessionId, SessionState, SubscriberId, TurnId,
};
use ide_thread::{Answer, Thread, UserMessage};

mod sessions;

pub use sessions::{Link, Rested, Sessions, Sleeper, Then, Unreached, Unsent};

/// What an agent tab attaches to: a running session of the registry, the badge that says whom it works for, and the
/// title the tab shows.
pub struct Attach {
    pub session: SessionId,
    /// The words of the badge over the conversation, such as "Auftrag CSV-Export · Builder".
    pub badge: String,
    pub title: String,
    /// The registry the session runs in.
    pub sessions: Rc<dyn Sessions>,
}

/// Who learns whether the agent took an answer.
type Receipt = Then<Result<(), Unsent>>;

/// A tab's own session as it started, with the first batch, or why it did not.
type Started = Result<(Driven, Option<Batch>), LaunchError>;

/// How a prompt the registry took went out.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Handed {
    /// The session holds it for the turn it begins.
    Turn(TurnId),
    /// It went out, or the server keeps it until it does, with the agent's id of the message where one is known.
    Out(Option<String>),
}

/// An agent tab's subscription to its session in the registry.
#[derive(Clone)]
pub(crate) struct Driven {
    session: SessionId,
    subscriber: SubscriberId,
    sessions: Rc<dyn Sessions>,
    badge: String,
    kind: PathKind,
    /// Whether the tab started the session for the user, so it ends with the tab and nobody logs what happens in it.
    own: bool,
    /// The prompts handed out under an id whose outcome is not settled, by the id, so one sent again under it carries
    /// what it carried the first time, as the editor's unsaved contents for its checkpoint (E424).
    unsettled: Rc<RefCell<HashMap<String, Prompt>>>,
    /// Who waits for what came of the answer to a request, by the request's id (E283).
    receipts: Rc<RefCell<HashMap<String, Receipt>>>,
}

impl Driven {
    /// Subscribes to the session `attach` names; `done` gets the subscription on the main thread, later where the
    /// registry is in another process (E430), `None` when the session is gone or has ended.
    pub(crate) fn subscribe_then(attach: &Attach, done: impl FnOnce(Option<Driven>) + 'static) {
        let (session, sessions, badge) = (attach.session, attach.sessions.clone(), attach.badge.clone());
        let then = move |subscribed: Option<(SubscriberId, PathKind)>| {
            done(subscribed.map(|(subscriber, kind)| Driven {
                session,
                subscriber,
                sessions,
                badge,
                kind,
                own: false,
                unsettled: Rc::default(),
                receipts: Rc::default(),
            }));
        };
        attach.sessions.subscribe_then(attach.session, Box::new(then));
    }

    /// Starts the tab's own session `launch` describes in `sessions` and subscribes to it; `done` gets it with the
    /// first batch, the snapshot, on the main thread, later where the registry is in another process (E430).
    pub(crate) fn start_then(sessions: &Rc<dyn Sessions>, launch: Launch, done: impl FnOnce(Started) + 'static) {
        let registry = Rc::clone(sessions);
        let then = move |started: Result<SessionId, LaunchError>| match started {
            Ok(session) => Driven::own_then(&registry, session, done),
            Err(error) => done(Err(error)),
        };
        sessions.start_then(launch, Box::new(then));
    }

    /// Starts the tab's own session `launch` describes in this process's registry, as the own agent and a played
    /// recording run, and subscribes to it; with the first batch, the snapshot.
    #[cfg(any(feature = "own-agent", feature = "selftest", test))]
    pub(crate) fn start(sessions: &Rc<dyn Sessions>, launch: Launch) -> Result<(Driven, Option<Batch>), LaunchError> {
        let session = sessions.start(launch)?;
        let found: Rc<RefCell<Option<Started>>> = Rc::default();
        let into = Rc::clone(&found);
        Driven::own_then(sessions, session, move |own| *into.borrow_mut() = Some(own));
        let own = found.borrow_mut().take();
        own.unwrap_or_else(|| Err(LaunchError::Start(String::new())))
    }

    /// The tab's own `session`, which `sessions` just started, subscribed to, with the first batch, for `done` on the
    /// main thread.
    fn own_then(sessions: &Rc<dyn Sessions>, session: SessionId, done: impl FnOnce(Started) + 'static) {
        let registry = Rc::clone(sessions);
        let then = move |subscribed: Option<(SubscriberId, PathKind)>| {
            let Some((subscriber, kind)) = subscribed else {
                registry.end(session);
                return done(Err(LaunchError::Start(String::new())));
            };
            let driven = Driven {
                session,
                subscriber,
                sessions: registry,
                badge: String::new(),
                kind,
                own: true,
                unsettled: Rc::default(),
                receipts: Rc::default(),
            };
            let first = driven.take();
            done(Ok((driven, first)));
        };
        sessions.subscribe_then(session, Box::new(then));
    }

    /// How the tab reaches the session.
    pub(crate) fn link(&self) -> Link {
        self.sessions.link(self.session)
    }

    /// Reads the session again after its server and the app did not understand each other (E471).
    pub(crate) fn read_again(&self) {
        self.sessions.read_again(self.session);
    }

    /// Whether a prompt whose outcome was unclear can go out again under its id (E424).
    pub(crate) fn runs_once(&self) -> bool {
        self.sessions.runs_once(self.session)
    }

    /// How long the id of a prompt whose outcome was unclear is asked after.
    pub(crate) fn asks_within(&self) -> std::time::Duration {
        self.sessions.asks_within(self.session)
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

    pub(crate) fn id(&self) -> SessionId {
        self.session
    }

    pub(crate) fn outlives_app(&self) -> bool {
        self.sessions.outlives_app(self.session)
    }

    pub(crate) fn badge(&self) -> &str {
        &self.badge
    }

    /// Whether the session runs on another path than Claude and has not ended, such as while it opens or waits for
    /// a sign-in.
    pub(crate) fn runs_other_path(&self) -> bool {
        matches!(self.kind, PathKind::Codex | PathKind::OpenCode | PathKind::Acp)
            && self.state().is_some_and(|state| !state.ended)
    }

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

    /// Switches the mode and hands `done` whether it took, on the main thread.
    pub(crate) fn set_mode_then(&self, mode: &str, done: impl FnOnce(Result<(), Explained>) + 'static) {
        let command = Command::SetMode(mode.to_string());
        self.sessions
            .ask_then(self.session, command, None, Box::new(move |reply| done(applied(reply))));
    }

    /// Sets the setting `option` to `value` and hands `done` whether it took, on the main thread.
    pub(crate) fn set_option_then(
        &self,
        option: &str,
        value: &str,
        done: impl FnOnce(Result<(), Explained>) + 'static,
    ) {
        let command = Command::SetOption {
            option: option.to_string(),
            value: value.to_string(),
        };
        self.sessions
            .ask_then(self.session, command, None, Box::new(move |reply| done(applied(reply))));
    }

    /// The reply to `command` where the registry gives it at once; `None` while it is under way, and `late` gets it
    /// when it comes (E430).
    fn ask_now(
        &self,
        command: Command,
        once: Option<String>,
        late: impl FnOnce(Result<Reply, Unreached>) + 'static,
    ) -> Option<Result<Reply, Unreached>> {
        let now: Rc<std::cell::RefCell<Option<Result<Reply, Unreached>>>> = Rc::default();
        let waiting = Rc::new(std::cell::Cell::new(true));
        let (heard, asking) = (Rc::clone(&now), Rc::clone(&waiting));
        let done = move |reply| match asking.get() {
            true => *heard.borrow_mut() = Some(reply),
            false => late(reply),
        };
        self.sessions.ask_then(self.session, command, once, Box::new(done));
        waiting.set(false);
        now.borrow_mut().take()
    }

    /// Hands `message` to the driver's queue, which sends it after the turn that runs; `done` hears whether it did,
    /// on the main thread. `once` names it for a server that runs it at most once (E424).
    pub(crate) fn send_then(
        &self,
        message: UserMessage,
        once: Option<String>,
        done: impl FnOnce(Result<(), Unsent>) + 'static,
    ) {
        let prompt = Prompt {
            message,
            ..Prompt::default()
        };
        self.prompt_then(prompt, once, move |sent| done(sent.map(|_| ())));
    }

    /// Hands `prompt` to the driver, which sends it once no turn runs; `done` hears the turn it begins, on the main
    /// thread, after the commands sent before it (E430), or that it went out where a server that runs `once` at most
    /// once took it before: it keeps it until it goes out (E424, C2), or took it into the turn that ran (E457).
    pub(crate) fn prompt_then(
        &self,
        prompt: Prompt,
        once: Option<String>,
        done: impl FnOnce(Result<Handed, Unsent>) + 'static,
    ) {
        if let Some(once) = &once {
            self.unsettled.borrow_mut().insert(once.clone(), prompt.clone());
        }
        let (sessions, session, own) = (Rc::clone(&self.sessions), self.session, self.own);
        let (unsettled, kept) = (Rc::clone(&self.unsettled), once.clone());
        let then = move |asked: Result<Reply, Unreached>| {
            if let Some(once) = kept.filter(|_| !matches!(asked, Err(Unreached::Unanswered))) {
                unsettled.borrow_mut().remove(&once);
            }
            sent_as(asked, &sessions, session, own, done);
        };
        self.sessions
            .ask_then(self.session, Command::Send(prompt), once, Box::new(then));
    }

    /// Sends again under `once` the prompt first handed out under it, as it was then, or `message` with the editors'
    /// unsaved `buffers` it kept where this tab does not hold it any more, as after the app started again (E424).
    pub(crate) fn prompt_again(
        &self,
        message: UserMessage,
        buffers: Vec<(std::path::PathBuf, Vec<u8>)>,
        once: String,
        done: impl FnOnce(Result<Handed, Unsent>) + 'static,
    ) {
        let kept = self.unsettled.borrow().get(&once).cloned();
        #[cfg(not(feature = "checkpoints"))]
        drop(buffers);
        let prompt = kept.unwrap_or(Prompt {
            message,
            #[cfg(feature = "checkpoints")]
            buffers,
            ..Prompt::default()
        });
        self.prompt_then(prompt, Some(once), done);
    }

    /// Hands `message` to the turn that runs, at once; `done` hears the agent's id of it, on the main thread. Sent again
    /// under its `once`, a server that never saw it takes it as the next prompt where the turn ended meanwhile (E457).
    pub(crate) fn steer_then(
        &self,
        message: UserMessage,
        once: Option<String>,
        done: impl FnOnce(Result<Option<String>, Unsent>) + 'static,
    ) {
        let then = move |asked: Result<Reply, Unreached>| {
            done(handed(asked).map(|handed| match handed {
                Handed::Out(id) => id,
                Handed::Turn(_) => None,
            }));
        };
        self.sessions
            .ask_then(self.session, Command::Steer(message), once, Box::new(then));
    }

    /// Asks where the prompt of `turn` stands, as the session keeps it apart from its feed (E427); `done` hears it on
    /// the main thread, `None` where the registry did not say.
    pub(crate) fn delivery_then(&self, turn: TurnId, done: impl FnOnce(Option<Delivery>) + 'static) {
        let then = move |reply: Result<Reply, Unreached>| match reply {
            Ok(Reply::Delivery(delivery)) => done(Some(delivery)),
            _ => done(None),
        };
        self.sessions
            .ask_then(self.session, Command::Delivery(turn), None, Box::new(then));
    }

    /// Runs `command`, whose reply says nothing the tab needs, after the commands before it.
    fn tell(&self, command: Command) {
        self.sessions.ask_then(self.session, command, None, Box::new(drop));
    }

    /// Stops the turn that runs; the station's work goes on.
    pub(crate) fn stop_turn(&self) {
        self.tell(Command::StopTurn);
    }

    /// Stops the subagent or background item `task`.
    pub(crate) fn stop_task(&self, task: &str) {
        self.tell(Command::StopTask(task.to_string()));
    }

    /// Switches the session's model, where the path can while it runs.
    pub(crate) fn set_model(&self, model: &str) {
        let (sessions, session, own) = (Rc::clone(&self.sessions), self.session, self.own);
        let switched = model.to_string();
        let then = move |reply: Result<Reply, Unreached>| match reply {
            Ok(Reply::Applied(Ok(()))) if !own => sessions.model_switched(session, &switched),
            Ok(Reply::Applied(Err(why))) => ide_core::diag::report("switching the model", why),
            _ => {}
        };
        let command = Command::SetModel(model.to_string().into());
        self.sessions.ask_then(self.session, command, None, Box::new(then));
    }

    /// Switches the session's reasoning effort, where the path can while it runs.
    pub(crate) fn set_effort(&self, effort: &str) {
        let then = |reply: Result<Reply, Unreached>| {
            if let Ok(Reply::Applied(Err(why))) = reply {
                ide_core::diag::report("switching the effort", why);
            }
        };
        let command = Command::SetEffort(Some(effort.to_string()));
        self.sessions.ask_then(self.session, command, None, Box::new(then));
    }

    /// Answers the permission request `request` with the input the user edited and the rules to keep.
    pub(crate) fn answer_permission_as(&self, request: &str, answer: PermissionAnswer) -> Result<(), Explained> {
        self.answer(
            request,
            Command::AnswerPermission {
                request: request.to_string(),
                answer: answer.into(),
            },
        )
    }

    /// Answers the permission request `request` with the option at `option` in its list, or dismisses it.
    pub(crate) fn answer_option(&self, request: &str, option: Option<usize>) -> Result<(), Explained> {
        self.answer(
            request,
            Command::AnswerPermission {
                request: request.to_string(),
                answer: option.map_or(PermissionReply::Dismiss, PermissionReply::Option),
            },
        )
    }

    pub(crate) fn answer_questions(&self, request: &str, answers: Vec<Answer>) -> Result<(), Explained> {
        self.answer(
            request,
            Command::AnswerQuestions {
                request: request.to_string(),
                answers,
            },
        )
    }

    pub(crate) fn answer_plan(&self, request: &str, answer: PlanAnswer) -> Result<(), Explained> {
        self.answer(
            request,
            Command::AnswerPlan {
                request: request.to_string(),
                answer,
            },
        )
    }

    /// Hands `command`, an answer to `request`, to the session; where the registry answers later, `Ok` says the answer
    /// is under way and a refusal shows in the tabs on the session then, the request still waiting in the thread.
    fn answer(&self, request: &str, command: Command) -> Result<(), Explained> {
        let (sessions, session, own, asked) = (Rc::clone(&self.sessions), self.session, self.own, request.to_string());
        let receipts = Rc::clone(&self.receipts);
        let took = move |reply: Result<Reply, Unreached>| {
            let result = answered(reply);
            if result.is_ok() && !own {
                sessions.answered(session, &asked);
            }
            let heard = receipts.borrow_mut().remove(&asked);
            if let Some(heard) = heard {
                heard(result.clone());
            }
            result.map_err(|unsent| unsent.why().clone())
        };
        let late = {
            let took = took.clone();
            move |reply| {
                if let Err(why) = took(reply) {
                    ide_core::diag::report("answering a request", &why);
                    let refused = splat_i18n::t("Der Agent hat die Antwort nicht angenommen.");
                    crate::tab_driven::tell_tabs(session, &format!("{refused} {why}"));
                }
            }
        };
        self.ask_now(command, None, late).map_or(Ok(()), took)
    }

    /// Has `heard` learn what came of the next answer to `request`, which may be later than the call that gives it.
    pub(crate) fn on_answered(&self, request: &str, heard: Receipt) {
        self.receipts.borrow_mut().insert(request.to_string(), heard);
    }

    /// Leaves the session: the tab's own ends, one it did not start runs on without the tab's feed.
    pub(crate) fn leave(&self) {
        if self.own {
            self.sessions.end(self.session);
        } else {
            self.tell(Command::Unsubscribe(self.subscriber));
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
    /// Hands `command` to the session after the commands before it (E430); where it did not take it, the tabs on the
    /// session say so.
    fn run(&self, command: Command) {
        let session = self.0.session;
        let then = move |reply: Result<Reply, Unreached>| {
            if let Err(why) = applied_own(reply) {
                ide_core::diag::report("a setting of the own agent", &why);
                crate::tab_driven::tell_tabs(session, &why.0);
            }
        };
        self.0.sessions.ask_then(session, command, None, Box::new(then));
    }

    /// Switches the model, with its price and context window as its endpoint lists them.
    pub(crate) fn set_model(&self, model: &str, price: Option<ide_agent::Price>, context: Option<u64>) {
        self.run(Command::SetModel(ide_session::PickedModel {
            model: model.to_string(),
            price,
            context,
        }));
    }

    /// The reasoning effort; the provider's own when `None`.
    pub(crate) fn set_effort(&self, effort: Option<&str>) {
        self.run(Command::SetEffort(effort.map(str::to_string)));
    }

    pub(crate) fn set_profile(&self, profile: ide_agent::Profile) {
        self.run(Command::Own(ide_session::OwnCommand::SetProfile(profile)));
    }

    pub(crate) fn set_approval(&self, approval: ide_agent::Approval) {
        self.run(Command::Own(ide_session::OwnCommand::SetApproval(approval)));
    }

    /// Switches the thread's sandbox, which holds from the next tool call.
    pub(crate) fn set_sandbox(&self, on: bool) {
        self.run(Command::Own(ide_session::OwnCommand::SetSandbox(on)));
    }

    /// Takes back the rights beyond the sandbox the user granted the thread (E359).
    pub(crate) fn revoke_grants(&self) {
        self.run(Command::Own(ide_session::OwnCommand::RevokeGrants));
    }

    /// The session's policy; `None` once it is gone, or while a registry in another process has not told it yet.
    pub(crate) fn policy(&self) -> Option<ide_agent::Policy> {
        match self.0.command(Command::Own(ide_session::OwnCommand::Policy)) {
            Some(Reply::Policy(policy)) => policy,
            _ => None,
        }
    }
}

/// Hands `done` what the registry's reply `asked` to a prompt says: the turn it begins, or why it did not go out; a
/// session the tab did not start hears of the user's message.
fn sent_as(
    asked: Result<Reply, Unreached>,
    sessions: &Rc<dyn Sessions>,
    session: SessionId,
    own: bool,
    done: impl FnOnce(Result<Handed, Unsent>),
) {
    let handed = handed(asked);
    if !own && matches!(handed, Ok(Handed::Turn(_))) {
        sessions.intervened(session);
    }
    done(handed);
}

/// What the registry's reply `asked` to a prompt or a message for the running turn says. Either is answered as the
/// other was where a server that runs an id once answers again what it answered the first time (E457).
fn handed(asked: Result<Reply, Unreached>) -> Result<Handed, Unsent> {
    match asked {
        Ok(Reply::Sent(Ok(turn))) => Ok(Handed::Turn(turn)),
        Ok(Reply::Steered(Ok(id))) => Ok(Handed::Out(id)),
        Ok(Reply::Done) => Ok(Handed::Out(None)),
        Ok(Reply::Sent(Err(error)) | Reply::Steered(Err(error))) => Err(Unsent::Refused(Explained(error.to_string()))),
        asked => Err(not_sent(asked)),
    }
}

/// What came of a command to the own agent, as the user reads it.
#[cfg(feature = "own-agent")]
fn applied_own(reply: Result<Reply, Unreached>) -> Result<(), Explained> {
    match reply {
        Ok(Reply::Policy(_) | Reply::Applied(Ok(()))) => Ok(()),
        Ok(Reply::Applied(Err(why))) => Err(Explained(why.text)),
        Err(Unreached::Unreachable) => Err(unreachable()),
        Err(Unreached::Mismatch) => Err(mismatch()),
        Err(Unreached::Unsupported) => Err(unsupported()),
        Err(Unreached::Unanswered) => Err(Explained(
            splat_i18n::t("Die Sitzung hat nicht rechtzeitig geantwortet.").to_owned(),
        )),
        _ => Err(gone()),
    }
}

/// What came of switching a mode or setting, as the user reads it.
fn applied(reply: Result<Reply, Unreached>) -> Result<(), Explained> {
    match reply {
        Ok(Reply::Applied(Ok(()))) => Ok(()),
        Ok(Reply::Applied(Err(error))) => Err(Explained::of(&error)),
        Err(Unreached::Unsupported) => Err(unsupported()),
        _ => Err(gone()),
    }
}

/// What came of an answer to a request, as the user reads it.
fn answered(reply: Result<Reply, Unreached>) -> Result<(), Unsent> {
    match reply {
        Ok(Reply::Answered(Ok(()))) => Ok(()),
        Ok(Reply::Answered(Err(error))) => Err(Unsent::Refused(Explained(error.to_string()))),
        unanswered @ Err(Unreached::Unanswered) => Err(not_sent(unanswered)),
        Err(Unreached::Unreachable) => Err(Unsent::Refused(unreachable())),
        Err(Unreached::Mismatch) => Err(Unsent::Refused(mismatch())),
        Err(Unreached::Unsupported) => Err(Unsent::Refused(unsupported())),
        _ => Err(Unsent::Refused(gone())),
    }
}

/// Why a message the registry answered `asked` to did not go out, or may not have.
fn not_sent(asked: Result<Reply, Unreached>) -> Unsent {
    match asked {
        Err(Unreached::Unanswered) => Unsent::Unclear(Explained(
            splat_i18n::t("Die Sitzung hat nicht rechtzeitig geantwortet.").to_owned(),
        )),
        Err(Unreached::Unknowable) => Unsent::Unknowable(Explained(
            splat_i18n::t("Ob die Nachricht ankam, bleibt unklar.").to_owned(),
        )),
        Err(Unreached::Unreachable) => Unsent::Refused(unreachable()),
        Err(Unreached::Mismatch) => Unsent::Refused(mismatch()),
        Err(Unreached::Unsupported) => Unsent::Refused(unsupported()),
        _ => Unsent::Refused(gone()),
    }
}

/// Why a call did not take effect: the server and the app did not understand each other.
pub fn mismatch() -> Explained {
    Explained(splat_i18n::t("Der Server spricht eine andere Protokollversion als diese App.").to_owned())
}

/// Why a command did not take effect: the server does not know it.
pub(crate) fn unsupported() -> Explained {
    Explained(splat_i18n::t("Der Server kennt diesen Befehl nicht. Aktualisiere den Server.").to_owned())
}

/// Why a call did not reach the session: the server that runs it is not connected.
pub(crate) fn unreachable() -> Explained {
    Explained(splat_i18n::t("Der Server ist nicht erreichbar.").to_owned())
}

/// Why a call did not reach the session: it has ended.
pub(crate) fn gone() -> Explained {
    ide_session::words::gone()
}

#[cfg(test)]
mod tests;
