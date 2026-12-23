//! The parts of the answers to the client's requests that are read by name, named as the schema names them. Every
//! field is lenient: one of another type reads as missing, and unknown fields are skipped (`ide_agent_core::json`).
//! A field a strict reader types afterwards stays [`Value`], so that reader's error still says what was wrong.

use ide_agent_core::json::{Entries, List, lenient, object, present, raw, there};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::Value;

/// `initialize`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Initialized {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) user_agent: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) codex_home: Option<String>,
}

/// `thread/start`, `thread/resume` and `thread/fork`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ThreadOpened {
    #[serde(default, deserialize_with = "object")]
    pub(crate) thread: ThreadRef,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) model: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) model_provider: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) reasoning_effort: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) cwd: Option<String>,
    /// `Some` once it is there, which replaces the known policy even with none of its names.
    #[serde(default, deserialize_with = "there")]
    pub(crate) approval_policy: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    pub(crate) sandbox: Option<SandboxPolicy>,
}

/// A thread with its id and, in the answer to `thread/resume`, the heads of its turns.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ThreadRef {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) turns: List<TurnHead>,
}

/// The thread of an answer to `thread/start`, `thread/resume` or `thread/fork` kept as it came for the mapper, which
/// reads its history; `null` when it is missing.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ThreadAnswer {
    #[serde(default)]
    pub(crate) thread: Value,
}

/// A `SandboxPolicy`, such as `{"type": "workspaceWrite"}`.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct SandboxPolicy {
    #[serde(default, rename = "type", deserialize_with = "lenient")]
    pub(crate) kind: Option<String>,
}

/// An answer that names a turn: `turn/start` and `review/start`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TurnAnswer {
    #[serde(default, deserialize_with = "object")]
    pub(crate) turn: TurnHead,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) review_thread_id: Option<String>,
}

/// A turn's id and how it ended, as answers, notifications and the history of `thread/resume` hold it.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct TurnHead {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) status: Option<String>,
    /// Kept as it came for the error that reports it; `null` when it is missing.
    #[serde(default)]
    pub(crate) error: Value,
}

/// `account/read`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AccountRead {
    #[serde(default, deserialize_with = "object")]
    pub(crate) account: Option<AccountInfo>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) requires_openai_auth: bool,
}

/// The `account` of `account/read`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AccountInfo {
    #[serde(default, rename = "type", deserialize_with = "lenient")]
    pub(crate) kind: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) email: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) plan_type: Option<String>,
}

/// An answer with its list under `data`, which the caller types; `null` when it is missing.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Data {
    #[serde(default)]
    pub(crate) data: Value,
}

/// One page of a paginated list, whose entries the caller reads.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Page {
    /// `None` unless it is an array.
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) data: Option<Vec<Value>>,
    /// `None` when it is missing or `null`, which ends the list.
    #[serde(default)]
    pub(crate) next_cursor: Option<Cursor>,
}

/// A page's `nextCursor` that is there and not `null`.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum Cursor {
    Next(String),
    /// A cursor of another type, which follows no page but still says the list goes on.
    Other(IgnoredAny),
}

impl Cursor {
    pub(crate) fn next(&self) -> Option<&str> {
        match self {
            Cursor::Next(next) => Some(next),
            Cursor::Other(_) => None,
        }
    }
}

/// `mcpServerStatus/list`.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct McpServerList {
    /// `None` unless it is an array.
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) data: Option<List<McpServerStatus>>,
}

/// One server of `mcpServerStatus/list`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct McpServerStatus {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) name: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) auth_status: Option<String>,
    /// The tools by name.
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) tools: Entries<IgnoredAny>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) tools_error: Option<String>,
}

/// `skills/config/write`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SkillWritten {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) effective_enabled: Option<bool>,
}

/// `account/login/start`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LoginStart {
    #[serde(default, rename = "type", deserialize_with = "lenient")]
    pub(crate) kind: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) auth_url: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) login_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) user_code: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) verification_url: Option<String>,
}

/// `thread/goal/clear`.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct GoalCleared {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) cleared: bool,
}

/// An answer with a goal, which the caller types; `None` when it is missing or `null`.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct GoalAnswer {
    #[serde(default)]
    pub(crate) goal: Option<Value>,
}

/// `experimentalFeature/enablement/set`, whose `enablement` the caller types; `null` when it is missing.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct EnablementSet {
    #[serde(default)]
    pub(crate) enablement: Value,
}

/// `plugin/read`, whose `plugin` the caller types; `Some` once it is there, even as `null`.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct PluginRead {
    #[serde(default, deserialize_with = "raw")]
    pub(crate) plugin: Option<Value>,
}

/// The answer of `codex remote-control pair --json`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PairingAnswer {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) manual_pairing_code: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) pairing_code: Option<String>,
    /// Seconds since 1970.
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) expires_at: Option<u64>,
}

#[cfg(test)]
mod tests;
