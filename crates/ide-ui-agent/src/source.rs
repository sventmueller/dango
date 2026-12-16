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

    pub(crate) fn authenticate(&self, method: &str) -> Result<(), Explained> {
        self.handle()
            .map_or_else(|| Err(ide_session::no_session_to_sign_in()), |s| s.authenticate(method))
            .map_err(|e| Explained::of(&e))
    }

    /// Sets the setting `option` of a session on another path than Claude to `value`.
    pub(crate) fn set_option(&self, option: &str, value: &str) -> Result<(), Explained> {
        self.tab_session()
            .map_or_else(|| Err(crate::driven::gone()), |driven| driven.set_option(option, value))
    }

    /// Switches a session on another path than Claude to the mode `mode`.
    pub(crate) fn set_acp_mode(&self, mode: &str) -> Result<(), Explained> {
        self.tab_session()
            .map_or_else(|| Err(crate::driven::gone()), |driven| driven.set_mode(mode))
    }

    /// Answers the permission request `request` with the option at `option` in its list, or dismisses it.
    pub(crate) fn answer_option(&self, request: &str, option: Option<usize>) -> Result<(), Explained> {
        match self.tab_session() {
            Some(driven) => driven.answer_option(request, option),
            None => Err(ide_session::words::gone()),
        }
    }

    /// Runs the agent's own command `name` with `text`; none where the source has no way to run commands, so the
    /// command goes to the agent as typed text.
    pub(crate) fn send_command(&self, name: &str, text: &str) -> Option<Result<(), Explained>> {
        self.handle()?.run_command(name, text)
    }

    /// Sends `message` as a prompt, into the turn that runs for Claude; the CLI's id for it, which an ACP agent does
    /// not give.
    pub(crate) fn send(&self, message: UserMessage) -> Result<Option<String>, Explained> {
        match self {
            Source::Session(driven) => driven.steer(message),
            Source::Driven(driven) => driven.send(message).map(|()| None),
            _ => Err(ide_session::words::gone()),
        }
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
            return match &answer {
                PermissionAnswer::Allow { .. } => driven.answer_permission(request, true, None),
                PermissionAnswer::Deny { message, .. } => driven.answer_permission(request, false, Some(message)),
            };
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
        if let Some(session) = self.session() {
            session.set_effort(level);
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

/// What a failure Claude Code reports means for the tab.
pub(crate) fn problem_of(kind: &FailureKind) -> Option<Problem> {
    match kind {
        FailureKind::SignIn(why) => Some(Problem::SignIn(why.clone().unwrap_or_default())),
        FailureKind::NotFound => Some(Problem::NotFound),
        FailureKind::Start(why) => Some(Problem::Start(why.clone())),
        _ => None,
    }
}
