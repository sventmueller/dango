//! The paths a session takes to its agent, and what is a property of each: one table, [`PathKind::traits`], which a new
//! path fills in full before the crate builds.

use ide_core::unknown::reads_unknown_as;
use serde::{Deserialize, Serialize};

use crate::agents::{CODEX_PRESET, OPENCODE_PRESET};

/// Which path a session takes, without what it needs to start; one a newer version added reads as ACP, whose sessions
/// offer only what they say themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum PathKind {
    Claude,
    Codex,
    OpenCode,
    Acp,
    /// The own agent; a build without it reads it as a path it does not know.
    #[cfg_attr(not(feature = "own-agent"), serde(skip_deserializing))]
    Own,
    Scripted,
    /// A played recording of Claude Code.
    Replay,
}

reads_unknown_as!(PathKind, |_| PathKind::Acp);

/// When an agent takes a conversation up again after its session ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GoesOn {
    Always,
    /// By the agent's id of the conversation.
    ById,
    /// By its id, where the agent says it can.
    WhereOffered,
}

/// What a path's sessions can do and need, which the views and the driver ask instead of the path itself. What a session
/// that runs here says itself through its [`AgentSession`](ide_agent_core::AgentSession) is no part of it, except where
/// a view asks it of a session that runs elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathTraits {
    /// Claude Code itself runs, which alone has a CLI to rest and resume, permission rules and output styles.
    pub claude_code: bool,
    /// Another agent's own program runs, whose end and failures a tab tells in that program's words.
    pub other_program: bool,
    /// The program comes from a preset, which may switch its sandbox on.
    pub from_preset: bool,
    /// The agent takes a message into the turn that runs, where it reads it at its next step; the others take one
    /// prompt at a time. A session says the same through its `joining`.
    pub joins_turn: bool,
    /// The agent's own record names the prompts it took, also once the session is gone.
    pub records_prompts: bool,
    /// Model, effort and mode are confirmed in the settings the agent reports, not in the thread's head.
    pub reports_settings: bool,
    /// The agent tells of its subagents and background processes, so an empty list says that none run.
    pub reports_work: bool,
    /// The agent drops turns from the thread it keeps.
    pub reverts: bool,
    /// The session may join a server of the Mac that Remote Control reaches.
    pub shares_server: bool,
    /// The Leitstand shows an order's session on this path in an AI tab.
    pub shows_orders: bool,
    /// The agent runs inside this process, without a program of its own.
    pub in_process: bool,
    /// The session itself tells of every prompt that it was taken, so the end of a turn is no sign of it: the own
    /// agent may answer a prompt it could not keep, and Codex rests as well where a turn never began.
    pub(crate) proves_taking: bool,
    pub(crate) goes_on: GoesOn,
    /// The mode switches through the session's handle, as Claude switches it only once it answered.
    pub(crate) mode_on_handle: bool,
    /// The effort switches while the session runs.
    pub(crate) switches_effort: bool,
    /// The agent's own commands run by a call of their own rather than as typed text.
    pub(crate) runs_commands: bool,
    /// The agent restores files from its own history of them.
    pub(crate) rewinds_files: bool,
    /// The agent lists the stored conversations of a folder.
    pub(crate) lists_threads: bool,
    /// The preset a conversation continues with that the actions of the path forked; none on a path without actions.
    pub(crate) actions: Option<&'static str>,
    /// The agent's management works before its conversation opened.
    pub(crate) manages_unopened: bool,
    /// The app keeps the agent's MCP servers, also where a server runs the session.
    pub(crate) keeps_servers_here: bool,
}

/// A path that offers nothing beyond the calls every session takes.
const PLAIN: PathTraits = PathTraits {
    claude_code: false,
    other_program: false,
    from_preset: false,
    joins_turn: false,
    records_prompts: false,
    reports_settings: false,
    reports_work: false,
    reverts: false,
    shares_server: false,
    shows_orders: false,
    proves_taking: false,
    in_process: false,
    goes_on: GoesOn::Always,
    mode_on_handle: false,
    switches_effort: false,
    runs_commands: false,
    rewinds_files: false,
    lists_threads: false,
    actions: None,
    manages_unopened: false,
    keeps_servers_here: false,
};

const CLAUDE: PathTraits = PathTraits {
    claude_code: true,
    joins_turn: true,
    records_prompts: true,
    reports_work: true,
    shows_orders: true,
    goes_on: GoesOn::ById,
    mode_on_handle: true,
    switches_effort: true,
    rewinds_files: true,
    manages_unopened: true,
    ..PLAIN
};

const CODEX: PathTraits = PathTraits {
    other_program: true,
    joins_turn: true,
    reports_work: true,
    reverts: true,
    shares_server: true,
    proves_taking: true,
    goes_on: GoesOn::ById,
    lists_threads: true,
    actions: Some(CODEX_PRESET),
    ..PLAIN
};

const OPENCODE: PathTraits = PathTraits {
    other_program: true,
    reverts: true,
    goes_on: GoesOn::ById,
    runs_commands: true,
    actions: Some(OPENCODE_PRESET),
    ..PLAIN
};

const ACP: PathTraits = PathTraits {
    other_program: true,
    from_preset: true,
    reports_settings: true,
    goes_on: GoesOn::WhereOffered,
    keeps_servers_here: true,
    ..PLAIN
};

const OWN: PathTraits = PathTraits {
    proves_taking: true,
    in_process: true,
    ..PLAIN
};

const SCRIPTED: PathTraits = PathTraits {
    shows_orders: true,
    ..PLAIN
};

impl PathKind {
    pub const fn traits(self) -> &'static PathTraits {
        match self {
            PathKind::Claude => &CLAUDE,
            PathKind::Codex => &CODEX,
            PathKind::OpenCode => &OPENCODE,
            PathKind::Acp => &ACP,
            PathKind::Own => &OWN,
            PathKind::Scripted => &SCRIPTED,
            PathKind::Replay => &PLAIN,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [PathKind; 7] = [
        PathKind::Claude,
        PathKind::Codex,
        PathKind::OpenCode,
        PathKind::Acp,
        PathKind::Own,
        PathKind::Scripted,
        PathKind::Replay,
    ];

    fn with(has: impl Fn(&PathTraits) -> bool) -> Vec<PathKind> {
        ALL.into_iter().filter(|kind| has(kind.traits())).collect()
    }

    #[test]
    fn each_property_holds_on_its_paths_alone() {
        use PathKind::{Acp, Claude, Codex, OpenCode, Own};
        assert_eq!(with(|t| t.joins_turn), [Claude, Codex]);
        assert_eq!(with(|t| t.proves_taking), [Codex, Own]);
        assert_eq!(with(|t| t.other_program), [Codex, OpenCode, Acp]);
        assert_eq!(with(|t| t.reverts), [Codex, OpenCode]);
        assert_eq!(with(|t| t.reports_settings), [Acp]);
        assert_eq!(with(|t| t.goes_on == GoesOn::ById), [Claude, Codex, OpenCode]);
    }

    #[test]
    fn a_path_of_a_newer_version_reads_as_acp() {
        assert_eq!(serde_json::from_str::<PathKind>(r#""later""#).unwrap(), PathKind::Acp);
        let own = if cfg!(feature = "own-agent") {
            PathKind::Own
        } else {
            PathKind::Acp
        };
        assert_eq!(serde_json::from_str::<PathKind>(r#""own""#).unwrap(), own);
        assert_eq!(serde_json::to_string(&PathKind::OpenCode).unwrap(), r#""open_code""#);
    }
}
