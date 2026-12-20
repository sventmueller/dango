//! The MCP servers the app hands an ACP agent when its session starts, only in a trusted workspace (E22).

use ide_core::json::{As, List, NameValue};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum McpTransport {
    /// A program the agent starts.
    Stdio,
    /// Streamable HTTP.
    Http,
    Sse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum McpOrigin {
    /// The project's `.mcp.json`.
    Project,
    /// The user's own list in the app.
    User,
}

/// A server as it is handed over: names and values resolved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServerSpec {
    pub name: String,
    pub transport: McpTransport,
    /// The program, for `Stdio`.
    pub command: String,
    pub args: Vec<String>,
    /// The address, for `Http` and `Sse`.
    pub url: String,
    #[serde(with = "As::<List<NameValue>>")]
    pub env: Vec<(String, String)>,
    #[serde(with = "As::<List<NameValue>>")]
    pub headers: Vec<(String, String)>,
    pub origin: McpOrigin,
    /// Whether it is handed over.
    pub enabled: bool,
}
