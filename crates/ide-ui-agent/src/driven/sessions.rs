//! The registry as an agent tab reaches it, and what can keep a command from its session.

use ide_core::explain::Explained;
use ide_session::{Command, Driver, Handle, Launch, LaunchError, PathKind, Reply, SessionId, SubscriberId};

/// Why a command did not reach a session's reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unreached {
    /// The registry let the session go, or the server runs no such session.
    Gone,
    /// The registry did not answer in time, so the command may have taken effect or not.
    Unanswered,
    /// The server that runs the session is not connected, so the command did not go out (E426).
    Unreachable,
    /// The server and the app did not understand each other's message, so the command did not take effect (E434).
    Mismatch,
    /// The server says whether the command took effect stays unclear for good, as it ran when the server stopped, so
    /// asking again tells nothing more (F12).
    Unknowable,
}

/// Why a message did not go out, with why in one sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unsent {
    /// It did not go out.
    Refused(Explained),
    /// The session did not answer in time, so it may have gone out or not (E412).
    Unclear(Explained),
    /// Whether it went out stays unclear for good: the server will never know more, so nobody asks again (F12).
    Unknowable(Explained),
}

impl Unsent {
    pub fn why(&self) -> &Explained {
        match self {
            Unsent::Refused(why) | Unsent::Unclear(why) | Unsent::Unknowable(why) => why,
        }
    }
}

impl From<Explained> for Unsent {
    fn from(why: Explained) -> Unsent {
        Unsent::Refused(why)
    }
}

impl std::fmt::Display for Unsent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.why().fmt(f)
    }
}

/// How the tab reaches its session where another process runs it (E425, E426, E434).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Link {
    /// The registry answers.
    #[default]
    Here,
    /// The connection to the server broke and the app builds it again.
    Reconnecting,
    /// The server cannot be reached and the app has stopped trying for now.
    Lost,
    /// The server answers but no longer runs the session.
    Missing,
    /// The server and the app do not understand each other, in the user's words.
    Mismatch(Explained),
    /// The session runs in the app or through the stand-ins because no server took it, so it ends with the app.
    Fallback,
    /// The server is older than the app: its prompts carry no id, so one whose outcome stayed unclear is not sent
    /// again (R158).
    Older,
}

impl Link {
    /// Whether the registry takes the session's commands now.
    pub fn reaches(&self) -> bool {
        matches!(self, Link::Here | Link::Fallback | Link::Older)
    }
}

/// What hands a reply back to the tab, on the main thread.
pub type Then<T> = Box<dyn FnOnce(T)>;

/// The registry as an agent tab reaches it, by the session's id; the calls after `end` tell the registry's owner what
/// the user did in a session the tab did not start, which Dango records for its order (E184).
pub trait Sessions {
    /// Runs `command` on `session`; `None` once the registry let the session go. A registry in another process
    /// answers only what it keeps of the session without asking across, so the main thread never waits (E430).
    fn command(&self, session: SessionId, command: Command) -> Option<Reply>;
    /// As [`Sessions::command`], but tells a session that is gone from one the registry could not reach or that did
    /// not answer in time, which leaves open whether the command took effect (E412).
    fn ask(&self, session: SessionId, command: Command) -> Result<Reply, Unreached> {
        self.command(session, command).ok_or(Unreached::Gone)
    }
    /// Runs `command` on `session` and hands `done` the reply on the main thread: at once for a registry in this
    /// process, after the commands before it for one in another (E430). `once` names the command so a server runs it
    /// at most once when it is sent again (E424).
    fn ask_then(
        &self,
        session: SessionId,
        command: Command,
        once: Option<String>,
        done: Then<Result<Reply, Unreached>>,
    ) {
        let _ = once;
        done(self.ask(session, command));
    }
    /// Subscribes to `session` and hands `done` the subscriber and the path it takes, on the main thread: at once for
    /// a registry in this process, once a feed is open there with its snapshot waiting for one in another (E430);
    /// `None` when the session is gone or has ended.
    fn subscribe_then(&self, session: SessionId, done: Then<Option<(SubscriberId, PathKind)>>) {
        match self.command(session, Command::Subscribe) {
            Some(Reply::Subscribed {
                subscriber: Some(subscriber),
                kind,
            }) => done(Some((subscriber, kind))),
            _ => done(None),
        }
    }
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
    /// How the tab reaches `session`.
    fn link(&self, session: SessionId) -> Link {
        let _ = session;
        Link::Here
    }
    /// Whether the registry runs a command sent again under the same `once` at most once (E424), so a prompt whose
    /// outcome was unclear can go out again.
    fn runs_once(&self, session: SessionId) -> bool {
        let _ = session;
        false
    }
    /// Starts the session `launch` describes in this process, whose requests all go to the user.
    fn start(&self, launch: Launch) -> Result<SessionId, LaunchError>;
    /// Starts the session `launch` describes where it can run, in a server where there is one, and hands `done` the
    /// result on the main thread, later where that is another process (E430); a session there is subscribed to before
    /// `done` runs, with its snapshot waiting.
    fn start_then(&self, launch: Launch, done: Then<Result<SessionId, LaunchError>>) {
        done(self.start(launch));
    }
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
