//! What an order asks of a session to start, and what the session starts with once its program was looked for.

use std::path::PathBuf;

use ide_factory::event::Phase;
use ide_factory::routing::RankEntry;
use ide_factory::{OrderId, Role};

/// What an order asked of a session to start.
pub(super) struct Wanted {
    pub(super) order: OrderId,
    pub(super) role: Role,
    pub(super) entry: RankEntry,
    pub(super) resume: Option<String>,
    pub(super) worktree: PathBuf,
    pub(super) frozen: Option<PathBuf>,
}

/// The program a session starts, as looked for on the login shell's PATH.
pub(super) enum Program {
    Claude(PathBuf),
    /// Codex with an app server of its own (E193), and the MCP servers its configuration starts, which the order
    /// switches off (E191).
    Codex(PathBuf, Vec<String>),
    /// The own agent with what its thread starts with (E171).
    Own(Box<ide_agent::Config>),
    /// The scripted session of the self-test (F61).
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
    /// The routing entry's place the order's phase named when the session was asked for.
    pub(super) index: usize,
    pub(super) entry: RankEntry,
    pub(super) resume: Option<String>,
    /// The id a new session takes where the path lets it be chosen, which resumes it later (A15).
    pub(super) session_id: Option<String>,
    pub(super) worktree: PathBuf,
    /// The agent configuration frozen for the order (E172).
    pub(super) frozen: Option<PathBuf>,
    /// Folders outside the worktree the order's build reads, such as path dependencies beside the repository (E188).
    pub(super) read_roots: Vec<PathBuf>,
    pub(super) program: Program,
    pub(super) login: Vec<(String, String)>,
    /// The login shell's environment without credentials, which the order's sessions get (E186).
    pub(super) env: Vec<(String, String)>,
    /// The folder where a builder asks for checks (E493).
    pub(super) desk: Option<PathBuf>,
}

/// The routing entry's place of the session of `role` that `phase` waits to start, if it waits for one.
pub(super) fn starting(phase: &Phase, role: Role) -> Option<usize> {
    match phase {
        Phase::Starting { role: wanted, index } if *wanted == role => Some(*index),
        _ => None,
    }
}

/// Whether a session of `role` from the entry at `index` is still what an order in `phase` waits for, while the app
/// does not quit; a session nobody waits for would run on in a worktree that may be going.
pub(super) fn still_wanted(phase: Option<&Phase>, role: Role, index: usize, quitting: bool) -> bool {
    !quitting && phase.and_then(|phase| starting(phase, role)) == Some(index)
}
