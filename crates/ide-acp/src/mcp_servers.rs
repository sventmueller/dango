//! The user's own MCP servers for the ACP agents (E146), listed in the app's state, whose secret values live in the
//! keychain under [`secret_account`] and never in the state file (R42), and the projects' servers the user switched off.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use ide_core::settings::StateKey;

use crate::mcp::{McpOrigin, McpServerSpec, McpTransport};

/// A server of the user's list as the state file keeps it: the names of its variables and headers, whose values are
/// in the keychain.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StoredMcpServer {
    pub name: String,
    pub transport: Option<McpTransport>,
    pub command: String,
    pub args: Vec<String>,
    pub url: String,
    /// The names of the program's variables.
    pub env: Vec<String>,
    /// The names of the headers.
    pub headers: Vec<String>,
    pub disabled: bool,
}

/// The user's own servers, for every ACP agent.
pub const USER_SERVERS: StateKey<Vec<StoredMcpServer>> = StateKey::new("acpMcpServers", Vec::new);

/// The projects' servers the user switched off, as `<project>\n<name>`.
pub const SWITCHED_OFF: StateKey<Vec<String>> = StateKey::new("acpMcpServersOff", Vec::new);

/// The keychain account holding the secret values of the user's server `name`, as a JSON object
/// `{"env": {…}, "headers": {…}}`.
pub fn secret_account(name: &str) -> String {
    format!("mcp:{name}")
}

/// The user's server `stored` with the secret values `secrets` (`{"env": {…}, "headers": {…}}`) filled in.
pub fn user_server(stored: &StoredMcpServer, secrets: &Value) -> McpServerSpec {
    let filled = |names: &[String], key: &str| -> Vec<(String, String)> {
        names
            .iter()
            .map(|name| {
                let value = secrets[key][name].as_str().unwrap_or_default();
                (name.clone(), value.to_string())
            })
            .collect()
    };
    McpServerSpec {
        name: stored.name.clone(),
        transport: stored.transport.unwrap_or(McpTransport::Stdio),
        command: stored.command.clone(),
        args: stored.args.clone(),
        url: stored.url.clone(),
        env: filled(&stored.env, "env"),
        headers: filled(&stored.headers, "headers"),
        origin: McpOrigin::User,
        enabled: !stored.disabled,
    }
}

/// Whether the user switched off the project server `name` of `project`.
pub fn switched_off(off: &[String], project: &Path, name: &str) -> bool {
    let entry = format!("{}\n{name}", project.display());
    off.contains(&entry)
}

/// `off` with the project server `name` of `project` switched on or off.
pub fn switch(off: &mut Vec<String>, project: &Path, name: &str, on: bool) {
    let entry = format!("{}\n{name}", project.display());
    off.retain(|o| *o != entry);
    if !on {
        off.push(entry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_user_server_takes_its_secrets_from_outside_the_state() {
        let stored = StoredMcpServer {
            name: "api".into(),
            transport: Some(McpTransport::Http),
            url: "https://api.example".into(),
            headers: vec!["Authorization".into()],
            ..StoredMcpServer::default()
        };
        let spec = user_server(&stored, &json!({"headers": {"Authorization": "Bearer t"}}));
        assert_eq!(spec.headers, vec![("Authorization".into(), "Bearer t".into())]);
        assert!(!serde_json::to_string(&stored).unwrap().contains("Bearer"));
    }

    #[test]
    fn a_project_server_switches_off_per_project() {
        let mut off = Vec::new();
        switch(&mut off, Path::new("/p"), "docs", false);
        assert!(switched_off(&off, Path::new("/p"), "docs"));
        assert!(!switched_off(&off, Path::new("/q"), "docs"));
        switch(&mut off, Path::new("/p"), "docs", true);
        assert!(off.is_empty());
    }
}
