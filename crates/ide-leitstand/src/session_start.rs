//! What an order asks of a session to start, and what the session starts with once its program was looked for.

use std::path::PathBuf;

use ide_factory::ids::{ResumeId, StartId};
use ide_factory::routing::RankEntry;
use ide_factory::{OrderId, Role};

use super::session_account::RunsWith;

/// What an order asked of a session to start.
pub(super) struct Wanted {
    pub(super) order: OrderId,
    pub(super) start: StartId,
    pub(super) role: Role,
    pub(super) entry: RankEntry,
    pub(super) resume: Option<ResumeId>,
    pub(super) worktree: PathBuf,
    pub(super) frozen: PathBuf,
}

/// The program a session starts, as looked for on the login shell's PATH.
pub(super) enum Program {
    Claude(PathBuf),
    /// Codex with an app server of its own, and the MCP servers its configuration starts, which the order switches off.
    Codex(PathBuf, Vec<String>),
    /// The own agent with what its thread starts with.
    Own(Box<ide_agent::Config>),
    /// The agent of an order that reads connected services, run in bounds of its own.
    Limited(std::sync::Arc<dyn ide_session::turns::Turns>),
    /// The scripted session of the self-test.
    #[cfg(feature = "selftest")]
    Script(ide_session::Script),
    /// The path is not there, or the Leitstand does not start it.
    Missing,
    /// The path is there but cannot start, in the user's words.
    Unready(String),
}

/// A session ready to launch on the main thread, after its program and environment were looked for.
pub(super) struct Ready {
    pub(super) root: PathBuf,
    pub(super) order: OrderId,
    pub(super) title: String,
    pub(super) role: Role,
    pub(super) start: StartId,
    pub(super) entry: RankEntry,
    pub(super) resume: Option<ResumeId>,
    /// The id a new session takes where the path lets it be chosen, which resumes it later.
    pub(super) session_id: Option<ResumeId>,
    pub(super) worktree: PathBuf,
    /// The agent configuration frozen for the order.
    pub(super) frozen: PathBuf,
    /// Folders outside the worktree the order's build reads, such as path dependencies beside the repository.
    pub(super) read_roots: Vec<PathBuf>,
    pub(super) program: Program,
    pub(super) login: Vec<(String, String)>,
    /// The login shell's environment without credentials, which the order's sessions get.
    pub(super) env: Vec<(String, String)>,
    /// The account the session runs with, for an agent whose accounts can be switched.
    pub(super) account: Option<RunsWith>,
    /// The folder where a builder asks for checks.
    pub(super) desk: Option<PathBuf>,
}
