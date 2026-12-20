//! Where a tab's thread comes from: its own session in the registry, on any path, which a recording played for the
//! self-test can take the place of.

use ide_core::explain::Explained;

pub use ide_session::history::Resume;
use ide_session::{FailureKind, Handle, Offer, PathKind, PermissionAnswer, PlanAnswer};
use ide_thread::{Answer, Thread, UserMessage};

use crate::driven::Driven;
#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;

/// What keeps a tab from running a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Problem {
    /// The agent cannot skip the project's configuration and the workspace is not trusted (E16); the words for the
    /// user.
    Untrusted(String),
    /// The app starts no agent in a folder the user does not trust (`TrustPolicyHost::starts_untrusted`), which the
    /// overlay offers to trust.
    NotTrusted,
    /// The app refuses to trust the folder, as it is too broad, such as the home folder.
    TooBroad,
    /// The user has not yet let the remote workspace run programs on its server (E209), which the overlay asks.
    NotRunThere,
    /// No `claude` on the login shell's PATH.
    NotFound,
    /// The CLI has no usable sign-in.
    SignIn(String),
    /// The process did not start.
    Start(String),
    /// The agent's program is neither on the login shell's PATH outside the workspace nor installed by the app;
    /// the installation the app offers, if any.
    Missing(Option<Box<ide_session::install::Plan>>),
    /// The app installs the agent; how far it got.
    Installing(String),
    /// The ACP agent wants a sign-in before it opens a session.
    AcpSignIn,
    /// The own agent has no endpoint with a key and a model yet.
    #[cfg(feature = "own-agent")]
    NoModel,
    /// The ACP agent's program ended on its own after its session opened; the last line it wrote to stderr.
    Exited(Option<String>),
}

impl Problem {
    /// The reason in the user's words, for the problems that carry one.
    pub(crate) fn words(&self) -> Option<&str> {
        match self {
            Problem::Untrusted(words) | Problem::SignIn(words) | Problem::Start(words) | Problem::Installing(words) => {
                Some(words)
            }
            Problem::Exited(last) => last.as_deref(),
            _ => None,
        }
    }
}

pub(crate) enum Source {
    /// Nothing runs yet, or any more.
    Idle,
    /// Looking for `claude` and the login shell's environment; the cancel stops the folder's direnv or mise this runs
    /// once the start is no longer wanted (E376).
    Starting(ide_core::Cancel),
    /// The tab's own session, which the app's registry runs: Claude, Codex or OpenCode over their own protocols, an
    /// agent over ACP; in the self-test, a played recording.
    Session(Driven),
    /// A session of the registry the tab did not start, such as a work order's (E184).
    Driven(Driven),
}

impl Source {
    /// The Claude session of the tab's own, for what only Claude Code does.
    pub(crate) fn session(&self) -> Option<Handle> {
        self.handle().filter(|handle| handle.kind() == PathKind::Claude)
    }

    /// The handle of the tab's own session, on any path, for what only some paths offer.
    pub(crate) fn handle(&self) -> Option<Handle> {
        self.tab_session().and_then(Driven::handle)
    }

    /// The tab's own session in the registry, or the recording that plays instead.
    pub(crate) fn tab_session(&self) -> Option<&Driven> {
        match self {
            Source::Session(driven) => Some(driven),
            _ => None,
        }
    }

    /// The registry's session the tab follows, when it did not start its own.
    pub(crate) fn driven(&self) -> Option<&Driven> {
        match self {
            Source::Driven(driven) => Some(driven),
            _ => None,
        }
    }

    /// Whether a recording plays instead of a process, which a restart must not replace with a real `claude`.
    pub(crate) fn is_replay(&self) -> bool {
        self.tab_session().is_some_and(Driven::is_replay)
    }

    /// The thread as of the driver's last flush, when there is one.
    pub(crate) fn snapshot(&self) -> Option<Thread> {
        self.tab_session().or_else(|| self.driven()).and_then(Driven::snapshot)
    }

    pub(crate) fn capabilities(&self) -> Option<Offer> {
        match self {
            Source::Session(driven) | Source::Driven(driven) => driven.offer(),
            _ => None,
        }
    }

    /// What the CLI of the tab's own session offers, such as Claude Code's output styles.
    pub(crate) fn offer(&self) -> Option<Offer> {
        self.tab_session().and_then(Driven::offer)
    }

    /// The own agent's session, when the tab runs one.
    #[cfg(feature = "own-agent")]
    pub(crate) fn own_agent(&self) -> Option<crate::driven::OwnAgent> {
        self.tab_session().and_then(Driven::own_agent)
    }

    pub(crate) fn is_live(&self) -> bool {
        match self {
            Source::Session(driven) | Source::Driven(driven) => driven.is_live(),
            Source::Idle | Source::Starting(_) => false,
        }
    }

    /// The modes and settings of a session on another path than Claude, as an ACP agent's.
    pub(crate) fn acp_capabilities(&self) -> Option<ide_thread::Capabilities> {
        self.tab_session().and_then(Driven::settings)
    }

    /// Whether the tab runs Codex over its app-server.
    pub(crate) fn is_codex(&self) -> bool {
        self.handle().is_some_and(|handle| handle.kind() == PathKind::Codex)
    }

    /// Signs in with the agent's method `method`; `done` hears how it went, from another thread where a server runs
    /// the session (E430).
    pub(crate) fn authenticate_then(&self, method: &str, done: impl FnOnce(Result<(), Explained>) + Send + 'static) {
        let Some(handle) = self.handle() else {
            return done(Err(Explained::of(&ide_session::no_session_to_sign_in())));
        };
        handle.authenticate_then(method, move |signed| done(signed.map_err(|e| Explained::of(&e))));
    }

    /// Answers the permission request `request` with the option at `option` in its list, or dismisses it.
    pub(crate) fn answer_option(&self, request: &str, option: Option<usize>) -> Result<(), Explained> {
        match self.tab_session() {
            Some(driven) => driven.answer_option(request, option),
            None => Err(ide_session::words::gone()),
        }
    }

    /// Runs the agent's own command `name` with `text`, `done` hearing how it went, from another thread where a server
    /// runs the session (E430); false, without running it, where the source has no way to run commands, so the
    /// command goes to the agent as typed text.
    pub(crate) fn send_command_then(
        &self,
        name: &str,
        text: &str,
        done: impl FnOnce(Result<(), Explained>) + Send + 'static,
    ) -> bool {
        let Some(handle) = self.handle().filter(ide_session::Handle::runs_commands) else {
            return false;
        };
        handle.run_command_then(name, text, move |ran| {
            done(ran.unwrap_or_else(|| Err(ide_session::words::gone())))
        });
        true
    }

    /// What sends the tab's messages: its own session, into the turn that runs, or the one it follows.
    pub(crate) fn sender(&self) -> Option<Sender> {
        match self {
            Source::Session(driven) => Some(Sender::Steer(driven.clone())),
            Source::Driven(driven) => Some(Sender::Send(driven.clone())),
            _ => None,
        }
    }

    /// How the tab reaches its session, where one runs.
    pub(crate) fn link(&self) -> crate::Link {
        self.tab_session()
            .or_else(|| self.driven())
            .map_or_else(crate::Link::default, Driven::link)
    }

    pub(crate) fn interrupt(&self) {
        if let Some(driven) = self.tab_session().or_else(|| self.driven()) {
            driven.stop_turn();
        }
    }

    /// Answers the permission request `request`, with an edited input and rules to keep where Claude takes them; an
    /// order's session takes neither, as its bounds decide what it may do (E173).
    pub(crate) fn answer(&self, request: &str, answer: PermissionAnswer) -> Result<(), Explained> {
        if let Some(driven) = self.driven() {
            let answer = match answer {
                PermissionAnswer::Allow { .. } => PermissionAnswer::allow(),
                PermissionAnswer::Deny { message, .. } => PermissionAnswer::Deny {
                    message,
                    interrupt: false,
                },
            };
            return driven.answer_permission_as(request, answer);
        }
        match self.tab_session().filter(|driven| !driven.is_replay()) {
            Some(driven) => driven.answer_permission_as(request, answer),
            None => Err(ide_session::words::gone()),
        }
    }

    /// Answers the questions of request `request`, whichever agent asked them; an MCP server's form of Codex takes
    /// the answers as its fields.
    pub(crate) fn answer_questions(&self, request: &str, answers: Vec<Answer>) -> Result<(), Explained> {
        match self
            .driven()
            .or_else(|| self.tab_session().filter(|driven| !driven.is_replay()))
        {
            Some(driven) => driven.answer_questions(request, answers),
            None => Err(ide_session::words::gone()),
        }
    }

    /// Answers a plan; what a recording played for the self-test changed, which a session reports as an event.
    pub(crate) fn answer_plan(&self, request: &str, answer: PlanAnswer) -> Result<Vec<ide_thread::Change>, Explained> {
        #[cfg(feature = "selftest")]
        if let Some(driven) = self.tab_session().filter(|driven| driven.is_replay()) {
            return Ok(driven.replay_plan(request, answer));
        }
        match self.driven().or_else(|| self.tab_session()) {
            Some(driven) => driven.answer_plan(request, answer).map(|()| Vec::new()),
            None => Err(ide_session::words::gone()),
        }
    }

    pub(crate) fn stop_task(&self, task: &str) {
        if let Some(driven) = self.driven().or_else(|| self.tab_session()) {
            driven.stop_task(task);
        }
    }

    pub(crate) fn background(&self, call: &str) {
        if let Some(session) = self.session() {
            session.background(call);
        }
    }

    /// Switches the session's permission mode; `refused` gets the CLI's reason when it says no.
    pub(crate) fn set_mode(&self, mode: &str, refused: impl FnOnce(String) + Send + 'static) {
        if let Some(session) = self.session() {
            session.set_permission_mode(mode, refused);
        }
    }

    pub(crate) fn set_model(&self, model: &str) {
        if let Some(driven) = self.driven().or_else(|| self.tab_session()) {
            driven.set_model(model);
        }
    }

    pub(crate) fn set_effort(&self, level: &str) {
        if let Some(driven) = self.driven().or_else(|| self.tab_session()) {
            driven.set_effort(level);
        }
    }

    /// Ends the process: input closed, then the supervisor's signals, which the registry sends for the tab's own
    /// session. A session of the registry the tab did not start runs on; the tab only leaves its feed.
    pub(crate) fn end(&self) {
        if let Source::Starting(cancel) = self {
            cancel.cancel();
        }
        if let Some(driven) = self.driven().or_else(|| self.tab_session()) {
            driven.leave();
        }
    }

    /// What stops the start under way, when the tab is starting its session.
    pub(crate) fn starting(&self) -> Option<ide_core::Cancel> {
        match self {
            Source::Starting(cancel) => Some(cancel.clone()),
            _ => None,
        }
    }
}

/// What sends a tab's message, apart from the tab's state, so the reply may come while the tab takes in another.
pub(crate) enum Sender {
    /// The tab's own session, into the turn that runs where its agent takes that.
    Steer(Driven),
    /// A session the tab follows, into its driver's queue.
    Send(Driven),
}

impl Sender {
    /// Whether the registry runs a message sent again under the same id at most once (E424).
    pub(crate) fn runs_once(&self) -> bool {
        match self {
            Sender::Steer(driven) | Sender::Send(driven) => driven.runs_once(),
        }
    }

    /// Whether the message goes into the turn that runs.
    pub(crate) fn steers(&self) -> bool {
        matches!(self, Sender::Steer(_))
    }

    /// Sends `message`; `done` hears the agent's id for it, which an ACP agent does not give, on the main thread
    /// (E430). `once` names it for a server that runs it at most once (E424).
    pub(crate) fn send_then(
        self,
        message: UserMessage,
        once: Option<String>,
        done: impl FnOnce(Result<Option<String>, crate::Unsent>) + 'static,
    ) {
        match self {
            Sender::Steer(driven) => driven.steer_then(message, once, done),
            Sender::Send(driven) => driven.send_then(message, once, move |sent| done(sent.map(|()| None))),
        }
    }
}

/// What a failure Claude Code reports means for the tab.
pub(crate) fn problem_of(kind: &FailureKind) -> Option<Problem> {
    match kind {
        FailureKind::SignIn(why) => Some(Problem::SignIn(why.clone().unwrap_or_default())),
        FailureKind::NotFound => Some(Problem::NotFound),
        FailureKind::Start(why) => Some(Problem::Start(why.clone())),
        _ => None,
    }
}
