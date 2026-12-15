//! The hooks Codex runs, as `hooks/list` answers them.

use std::path::PathBuf;

use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Hooks {
    pub cwd: PathBuf,
    pub hooks: Vec<Hook>,
    /// What Codex warns about.
    #[serde(default)]
    pub warnings: Vec<String>,
    /// The hook files that could not be read.
    #[serde(default)]
    pub errors: Vec<HookError>,
}

/// A hook file that could not be read.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct HookError {
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hook {
    pub key: String,
    /// The event it runs on, such as `preToolUse`.
    #[serde(rename = "eventName")]
    pub event: String,
    /// Which tools or prompts it applies to.
    #[serde(default)]
    pub matcher: Option<String>,
    #[serde(flatten)]
    pub handler: HookHandler,
    /// The file that defines it.
    pub source_path: PathBuf,
    /// Where that file belongs, such as `user`, `project` or `plugin`.
    pub source: String,
    /// `managed`, `untrusted`, `trusted` or `modified`.
    pub trust_status: String,
    pub enabled: bool,
    /// Whether an administrator set it.
    #[serde(default)]
    pub is_managed: bool,
    #[serde(default)]
    pub plugin_id: Option<String>,
    #[serde(default)]
    pub timeout_sec: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "handlerType", rename_all = "camelCase")]
pub enum HookHandler {
    Command {
        command: String,
        /// Whether the turn goes on without waiting for it.
        #[serde(default, rename = "async")]
        background: bool,
    },
    /// A tool of an MCP server.
    McpTool {
        server: String,
        tool: String,
    },
    /// A prompt to the model.
    Prompt,
    Agent,
    /// A kind this crate does not know yet.
    #[serde(other)]
    Other,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_hook_reads_into_its_type() {
        let hook: Hook = crate::session::typed(json!({"key": "k", "eventName": "preToolUse", "matcher": "Bash",
            "handlerType": "command", "command": "./check.sh", "sourcePath": "/w/.codex/hooks.json",
            "source": "project", "trustStatus": "untrusted", "enabled": true, "isManaged": false,
            "currentHash": "h", "displayOrder": 0, "timeoutSec": 30}))
        .unwrap();
        assert_eq!(
            hook.handler,
            HookHandler::Command {
                command: "./check.sh".into(),
                background: false
            }
        );
    }
}
