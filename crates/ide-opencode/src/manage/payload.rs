//! The parts of the management calls' answers the crate reads, named as the schema names them; every field is lenient
//! (`ide_agent_core::json`).

use ide_agent_core::json::{Each, List, lenient, object};
use serde::Deserialize;

use crate::capabilities::payload::{Location, ModelRefInfo};
use crate::json::Cursor;

/// The `data` of `session.generate`.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Generated {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) text: Option<String>,
}

/// `GET /api/info`.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ServerInfo {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) version: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) pid: u64,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) urls: Each<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct McpServer {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) name: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) title: Option<String>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) status: McpStatus,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct McpStatus {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) status: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) error: Option<String>,
}

/// What a `Session.Info` says of a stored session.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct SessionInfo {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) title: Option<String>,
    #[serde(default, rename = "parentID", deserialize_with = "lenient")]
    pub(crate) parent_id: Option<String>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) fork: Fork,
    #[serde(default, deserialize_with = "object")]
    pub(crate) location: Location,
    #[serde(default, deserialize_with = "object")]
    pub(crate) time: Times,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) agent: Option<String>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) model: ModelRefInfo,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) cost: f64,
}

/// The session a fork was made from.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Fork {
    #[serde(default, rename = "sessionID", deserialize_with = "lenient")]
    pub(crate) session_id: Option<String>,
}

/// Created and updated, in milliseconds since 1970.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Times {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) created: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) updated: Option<f64>,
}

/// `GET /api/session`; `None` when its `data` is no array.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct SessionList {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) data: Option<List<SessionInfo>>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) cursor: Cursor,
}

/// The `data` of `session.revert.stage`.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Revert {
    #[serde(default, rename = "messageID", deserialize_with = "lenient")]
    pub(crate) message_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) files: List<FileChange>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct FileChange {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) file: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) patch: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) additions: u64,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) deletions: u64,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) status: Option<String>,
}

/// A stored credential; its secrets are not read.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Credential {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
    #[serde(default, rename = "integrationID", deserialize_with = "lenient")]
    pub(crate) integration_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) label: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) active: bool,
    #[serde(default, deserialize_with = "object")]
    pub(crate) value: CredentialValue,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct CredentialValue {
    #[serde(default, rename = "type", deserialize_with = "lenient")]
    pub(crate) kind: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct SavedPermission {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) action: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) resource: Option<String>,
    #[serde(default, rename = "projectID", deserialize_with = "lenient")]
    pub(crate) project_id: Option<String>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) time: Times,
}

/// A plugin; it counts only with an object as its source and its state.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Plugin {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) source: Option<PluginSource>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) state: Option<PluginState>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct PluginSource {
    #[serde(default, rename = "type", deserialize_with = "lenient")]
    pub(crate) kind: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) target: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) version: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) outdated: bool,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) updating: bool,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) path: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct PluginState {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) status: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) error: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct Skill {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) name: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) description: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) path: Option<String>,
}

#[cfg(test)]
mod tests;
