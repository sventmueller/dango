//! OpenAI Codex over its own app-server protocol (E147, "SDK first, ACP as fallback"): `codex app-server` on stdio,
//! a session that fills the shared thread model like an ACP session does, and the management calls Codex offers
//! beyond ACP (models, configuration, MCP servers, skills, plugins, hooks, goals, reviews, apps, experimental features,
//! account, usage, feedback), and side questions in an ephemeral thread beside the session's own.
//!
//! The protocol is the app-server's v2 as Codex 0.167 generates its schema; nothing of it leaves this crate but the
//! thread model's types and the small result types of `manage`. An older Codex is refused with
//! `SessionError::Unsupported`, so the app can use `codex-acp` through `ide-acp` instead. `docs/codex.md` lays down
//! the framing, the handshake and how each notification changes a thread.

#![forbid(unsafe_code)]

pub mod capabilities;
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub mod fuzzing;
pub mod launch;
pub mod manage;
pub mod mapping;
#[cfg(feature = "orders")]
pub mod order;
mod prompt;
pub mod protocol;
pub mod remote;
mod requests;
pub mod session;
#[cfg(any(test, feature = "testing"))]
pub mod test_server;
mod usage;
pub mod version;
pub mod wire;
mod ws;

pub use capabilities::{Account, Capabilities, Effort, MODES, Mode, Model};
pub use ide_agent_core::{
    AgentSession, Joining, OptionAnswers, PromptSigns, QuestionAnswers, SchemaPrompts, SessionSettings, TaskStops,
};
pub use launch::{ApprovalPolicy, Launch, SandboxMode};
pub use manage::{
    AccountState, App, AppSummary, CollaborationMode, ConfigEdit, ConfigWritten, DailyUsage, ExperimentalFeature,
    Feedback, FeedbackSent, Goal, GoalStatus, GoalUpdate, Hook, HookError, HookHandler, Hooks, Login, LoginStarted,
    Marketplace, MarketplaceAdded, MarketplaceError, MarketplaceLoadError, MarketplaceRemoved, MarketplaceUpgraded,
    McpLogin, McpServer, MemoryStatus, MergeStrategy, PermissionProfile, Plugin, PluginDetail, PluginHook,
    PluginInstalled, PluginList, PluginOrigin, PluginSkill, PluginSource, ReviewStarted, ReviewTarget, Skill, Skills,
    ThreadPage, ThreadQuery, ThreadSummary, Usage, UsageSummary,
};
pub use mapping::Mapper;
#[cfg(feature = "orders")]
pub use order::Confinement;
pub use remote::RemoteControl;
pub use session::{Choice, CodexError, Event, Reply, Session, SessionError};
pub use usage::read_usage;
pub use version::{TESTED, Version};

/// The id of the app-server connection on its threads; the ACP adapter's preset is `codex-acp`.
pub const AGENT: &str = "codex";

/// The parameters this crate sends with `initialize`, for tests that check them against the schema.
pub fn initialize_params() -> serde_json::Value {
    session::initialize_params()
}
