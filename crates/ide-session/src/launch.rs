//! What a session starts with: the path to the agent, the folder, the environment, the model, the session to resume,
//! the user's choices and whether the workspace is trusted (E22); with the feature `orders`, also a work order's
//! bounds (`crate::order`), and with `checkpoints` git for the checkpoint before each prompt.

use std::path::PathBuf;

use ide_core::json::named_field;
use ide_thread::Thread;
use serde::{Deserialize, Serialize};

use crate::path::PathKind;
use crate::tool_server::ToolServer;

mod portable;

pub(crate) use portable::confirmed;
pub use portable::{PortableLaunch, PortablePath};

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

/// The four paths to an agent, the own agent, and the scripted session of the tests.
pub enum AgentPath {
    /// Claude Code in stream-json mode (`ide-claude`).
    Claude {
        /// The `claude` executable.
        program: PathBuf,
        /// Whether the session connects to Remote Control as it starts; `None` follows the user's Claude settings.
        remote_control: Option<bool>,
        /// Where the session `Launch::resume` names branches off: it continues as a new session that ends just
        /// before a prompt, guarded so that the CLI refuses rather than drops more than that prompt's turn.
        rewind: Option<ide_thread::Rewind>,
    },
    /// Codex over its app server (`ide-codex`): a server of its own, or Codex's shared one that Remote Control reaches;
    /// an order's session always has its own.
    Codex {
        /// The `codex` executable.
        program: PathBuf,
        /// The release already read; the handshake reads it when `None`.
        version: Option<ide_codex::Version>,
        /// The app prepared the shared daemon for Remote Control, and the session joins it; only in a trusted folder.
        shared: bool,
    },
    /// OpenCode over its HTTP API (`ide-opencode`).
    OpenCode {
        /// The `opencode` executable.
        program: PathBuf,
        /// The release already read; the handshake reads it when `None`.
        version: Option<ide_opencode::Version>,
    },
    /// An ACP agent, as the app resolved its preset from the PATH (`ide-acp`).
    Acp(Box<ide_acp::Launch>),
    /// The app's own agent with its endpoint, key, model and workspace (`ide-agent`).
    #[cfg(feature = "own-agent")]
    Own(Box<ide_agent::Config>),
    /// The own agent continuing the conversation its store kept, which the caller read off the main thread.
    #[cfg(feature = "own-agent")]
    OwnStored(Box<ide_agent::Config>, Box<ide_agent::store::Stored>),
    /// An agent the caller runs anew for each turn, for an order that runs within bounds of the caller's own.
    #[cfg(feature = "orders")]
    Turns(std::sync::Arc<dyn crate::turns::Turns>),
    /// A session that plays a script, for the self-test and the tests.
    #[cfg(any(test, feature = "selftest"))]
    Scripted(crate::script::Script),
    /// A recording of Claude Code played into its thread by the caller, with no process behind it, for the
    /// self-test's AI tabs; it takes no prompts.
    #[cfg(any(test, feature = "selftest"))]
    Replay(Box<ide_claude::replay::Replay>),
}

impl AgentPath {
    /// Claude Code's `program`, as the user's Claude settings set Remote Control, with no rewind.
    pub fn claude(program: impl Into<PathBuf>) -> AgentPath {
        AgentPath::Claude {
            program: program.into(),
            remote_control: None,
            rewind: None,
        }
    }

    pub fn kind(&self) -> PathKind {
        match self {
            AgentPath::Claude { .. } => PathKind::Claude,
            AgentPath::Codex { .. } => PathKind::Codex,
            AgentPath::OpenCode { .. } => PathKind::OpenCode,
            AgentPath::Acp(_) => PathKind::Acp,
            #[cfg(feature = "orders")]
            AgentPath::Turns(_) => PathKind::Acp,
            #[cfg(feature = "own-agent")]
            AgentPath::Own(_) | AgentPath::OwnStored(..) => PathKind::Own,
            #[cfg(any(test, feature = "selftest"))]
            AgentPath::Scripted(_) => PathKind::Scripted,
            #[cfg(any(test, feature = "selftest"))]
            AgentPath::Replay(_) => PathKind::Replay,
        }
    }
}

/// The choices of a session the user drives, as the AI tab makes them today.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserChoices {
    /// The mode: Claude's permission mode, a Codex preset of `ide_codex::MODES`, an OpenCode agent; the path's own
    /// when `None`.
    pub mode: Option<String>,
    /// Whether the agent's sandbox is on: Claude is started in it by this, an agent over ACP has it in its launch.
    #[serde(default)]
    pub sandbox: bool,
    /// How free the agent that started the session is, for OpenCode and ACP agents, whose modes are known only once
    /// they run; the others get the `mode` closest to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freedom: Option<crate::Freedom>,
}

pub struct Launch {
    pub path: AgentPath,
    /// The folder the agent works in, the workspace's base path; for an order, its worktree.
    pub folder: PathBuf,
    /// The environment the agent gets: the login shell's, which the app filters for an order.
    pub env: Vec<(String, String)>,
    /// The model; the path's default when `None`.
    pub model: Option<String>,
    /// The reasoning effort; the path's default when `None`.
    pub effort: Option<String>,
    /// The agent's id of a session to resume; for the own agent, any value resumes the thread its store keeps.
    pub resume: Option<String>,
    /// The id a new session takes, where the path lets the caller choose it at the start (Claude: a UUID), so it can
    /// be resumed before its first turn named it.
    pub session_id: Option<String>,
    /// The thread to fill, such as one rebuilt from a transcript; a new one when `None`.
    pub thread: Option<Thread>,
    /// Whether the workspace is trusted; an untrusted one starts the agent without the project's configuration, hooks
    /// and MCP servers, or not at all where the agent cannot skip them.
    pub trusted: bool,
    /// The user's choices; an order's session takes its order's bounds instead.
    pub choices: UserChoices,
    /// How the client names the paths of a remote workspace whose session runs on that machine itself, in its server;
    /// `None` takes the map of `ide_remote::registry`, which a stand-in's session follows.
    pub there: Option<ide_remote::path_map::PathMap>,
    /// Whether the session's traffic with the agent is recorded in the log folder of the machine it runs on; only
    /// Claude's is so far.
    pub record_traffic: bool,
    /// The app's tools for the agent; only a trusted local workspace's session of the user gets them.
    pub tools: Option<ToolServer>,
    /// git for the checkpoint before each prompt; none are taken without it.
    #[cfg(feature = "checkpoints")]
    pub git: Option<ide_git::Git>,
    /// The work order the session works on, in its bounds; the user's session when `None`.
    #[cfg(feature = "orders")]
    pub order: Option<crate::order::Order>,
}

impl Launch {
    /// A launch of `path` in `folder` with `env` and `choices`, with the path's own model, in an untrusted workspace.
    pub fn new(
        path: AgentPath,
        folder: impl Into<PathBuf>,
        env: Vec<(String, String)>,
        choices: UserChoices,
    ) -> Launch {
        Launch {
            path,
            folder: folder.into(),
            env,
            model: None,
            effort: None,
            resume: None,
            session_id: None,
            thread: None,
            trusted: false,
            choices,
            there: None,
            record_traffic: false,
            tools: None,
            #[cfg(feature = "checkpoints")]
            git: None,
            #[cfg(feature = "orders")]
            order: None,
        }
    }

    /// Notes `thread` as the one whose agent is started, by which the processes below it are known as its own.
    pub fn belong_to(&mut self, thread: String) {
        let env = match &mut self.path {
            // An agent over ACP starts in the environment of its own launch.
            AgentPath::Acp(launch) => &mut launch.env,
            AgentPath::Claude { .. } | AgentPath::Codex { .. } | AgentPath::OpenCode { .. } => &mut self.env,
            #[cfg(feature = "own-agent")]
            AgentPath::Own(_) | AgentPath::OwnStored(..) => &mut self.env,
            #[cfg(feature = "orders")]
            AgentPath::Turns(_) => &mut self.env,
            #[cfg(any(test, feature = "selftest"))]
            AgentPath::Scripted(_) | AgentPath::Replay(_) => &mut self.env,
        };
        env.push((ide_process::OWNER.to_owned(), thread));
    }

    /// The launch once more without its thread, to start the agent again; `None` for a recording and the own agent,
    /// which no launch starts again.
    pub(crate) fn again(&self) -> Option<Launch> {
        let path = match &self.path {
            AgentPath::Claude {
                program,
                remote_control,
                rewind,
            } => AgentPath::Claude {
                program: program.clone(),
                remote_control: *remote_control,
                rewind: rewind.clone(),
            },
            AgentPath::Codex {
                program,
                version,
                shared,
            } => AgentPath::Codex {
                program: program.clone(),
                version: *version,
                shared: *shared,
            },
            AgentPath::OpenCode { program, version } => AgentPath::OpenCode {
                program: program.clone(),
                version: *version,
            },
            AgentPath::Acp(launch) => AgentPath::Acp(launch.clone()),
            #[cfg(feature = "own-agent")]
            AgentPath::Own(_) | AgentPath::OwnStored(..) => return None,
            #[cfg(feature = "orders")]
            AgentPath::Turns(turns) => AgentPath::Turns(turns.clone()),
            #[cfg(any(test, feature = "selftest"))]
            AgentPath::Scripted(script) => AgentPath::Scripted(script.clone()),
            #[cfg(any(test, feature = "selftest"))]
            AgentPath::Replay(_) => return None,
        };
        Some(Launch {
            path,
            folder: self.folder.clone(),
            env: self.env.clone(),
            model: self.model.clone(),
            effort: self.effort.clone(),
            resume: self.resume.clone(),
            session_id: self.session_id.clone(),
            thread: None,
            trusted: self.trusted,
            choices: self.choices.clone(),
            there: self.there.clone(),
            record_traffic: self.record_traffic,
            tools: self.tools.clone(),
            #[cfg(feature = "checkpoints")]
            git: None,
            #[cfg(feature = "orders")]
            order: self.order.clone(),
        })
    }
}

named_field!(of_reason, reason);
named_field!(of_program, program);

/// Why a session did not start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LaunchError {
    /// The agent cannot skip the project's configuration and the workspace is not trusted; the words for the user.
    Untrusted(#[serde(with = "of_reason")] String),
    NotFound(#[serde(with = "of_program")] PathBuf),
    /// The session did not start; the path's own words.
    Start(#[serde(with = "of_reason")] String),
    /// The path takes no role in work orders: nothing bounds it technically.
    #[cfg(feature = "orders")]
    NoRole {
        path: PathKind,
    },
    /// The path lacks what the order's contract needs in the release this build was tested with.
    #[cfg(feature = "orders")]
    Unsupported {
        path: PathKind,
        /// What it lacks.
        missing: String,
    },
    /// An order's session works in its worktree, and the launch named another folder.
    #[cfg(feature = "orders")]
    Folder {
        folder: PathBuf,
        worktree: PathBuf,
    },
}

impl std::fmt::Display for LaunchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LaunchError::Untrusted(why) => f.write_str(why),
            LaunchError::NotFound(program) => write!(f, "{} is not there", program.display()),
            LaunchError::Start(why) => write!(f, "the session did not start: {why}"),
            #[cfg(feature = "orders")]
            LaunchError::NoRole { path } => write!(f, "{path:?} takes no role in work orders: it has no sandbox"),
            #[cfg(feature = "orders")]
            LaunchError::Unsupported { path, missing } => write!(f, "{path:?} offers no {missing}"),
            #[cfg(feature = "orders")]
            LaunchError::Folder { folder, worktree } => write!(
                f,
                "an order's session works in {}, not in {}",
                worktree.display(),
                folder.display()
            ),
        }
    }
}

impl std::error::Error for LaunchError {}

#[cfg(feature = "orders")]
impl Launch {
    /// A launch of `path` in `folder`, the order's worktree, with `env` for `order`, with the path's own model and no
    /// checkpoints.
    pub fn ordered(
        path: AgentPath,
        folder: impl Into<PathBuf>,
        env: Vec<(String, String)>,
        order: crate::order::Order,
    ) -> Launch {
        let mut launch = Launch::new(path, folder, env, UserChoices::default());
        launch.order = Some(order);
        launch
    }

    /// The rule the launch implies: the order's, or the user's.
    pub fn rule(&self) -> Box<dyn crate::rule::RequestRule> {
        match &self.order {
            None => Box::new(crate::rule::UserRule),
            Some(order) => Box::new(crate::order::OrderRule {
                refuse_outside: order.refuse_outside,
            }),
        }
    }
}

pub(crate) struct Common {
    pub(crate) folder: PathBuf,
    pub(crate) env: Vec<(String, String)>,
    pub(crate) model: Option<String>,
    pub(crate) effort: Option<String>,
    pub(crate) resume: Option<String>,
    pub(crate) session_id: Option<String>,
    pub(crate) thread: Thread,
    pub(crate) trusted: bool,
    pub(crate) choices: UserChoices,
    /// The paths of the remote workspace the session works in, as the client names them.
    pub(crate) there: Option<ide_remote::path_map::PathMap>,
    pub(crate) record_traffic: bool,
    pub(crate) tools: Option<ToolServer>,
    #[cfg(feature = "orders")]
    pub(crate) order: Option<crate::order::Order>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_over_acp_is_told_whose_it_is_in_the_environment_it_starts_in() {
        let acp = ide_acp::Launch::new("someone", "Someone", "/bin/agent", Vec::new(), Vec::new(), "/w");
        let started = |path| {
            let mut launch = Launch::new(path, "/w", Vec::new(), UserChoices::default());
            launch.belong_to("t1".into());
            match launch.path {
                AgentPath::Acp(acp) => acp.env,
                _ => launch.env,
            }
        };
        let owned = [(ide_process::OWNER.to_owned(), "t1".to_owned())];
        assert_eq!(started(AgentPath::Acp(Box::new(acp))), owned);
        assert_eq!(started(AgentPath::claude("/bin/claude")), owned);
    }
}
