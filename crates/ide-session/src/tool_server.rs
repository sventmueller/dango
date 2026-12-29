//! A server of tools the app gives a session's agent beside the agent's own, spoken over MCP. The app hands it over with
//! the session, so the agent's configuration stays as the user wrote it.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// How long a call may take, since one may wait for the user or for other agents.
const LONGEST_CALL: std::time::Duration = std::time::Duration::from_secs(4000);

/// The server as the session's agent starts it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolServer {
    pub name: String,
    pub program: PathBuf,
    pub args: Vec<String>,
    /// The tools the agent runs without asking, since the app asks the user itself where it must.
    pub unasked: Vec<String>,
    /// The tools the agent's own mode decides about, as it does about its file edits.
    pub asked: Vec<String>,
    /// The variable, with its value, that proves whose program it is where a server that several sessions share starts
    /// it. The server sets it as the session starts, so it never crosses the wire.
    #[serde(skip)]
    pub proof: Option<(String, String)>,
    /// What an agent reads of the services behind it that passes on nothing a tool server says of itself. The server
    /// sets it as the session starts, so it never crosses the wire.
    #[serde(skip)]
    pub known: Option<String>,
}

impl ToolServer {
    pub(crate) fn hand_to_claude(&self, launch: &mut ide_claude::Launch) {
        let mut servers = serde_json::Map::new();
        servers.insert(
            self.name.clone(),
            serde_json::json!({
                "type": "stdio",
                "command": self.program,
                "args": self.args,
                "timeout": u64::try_from(LONGEST_CALL.as_millis()).unwrap_or(u64::MAX),
            }),
        );
        launch.mcp_config = Some(serde_json::json!({ "mcpServers": servers }));
        launch
            .allowed_tools
            .extend(self.unasked.iter().map(|tool| format!("mcp__{}__{tool}", self.name)));
    }

    pub(crate) fn hand_to_codex(&self, launch: &mut ide_codex::Launch) {
        let quoted = |text: &str| serde_json::Value::from(text).to_string();
        // Only the shared server gets the overrides with the thread; else they are arguments, which anyone can read.
        let proof = self.proof.as_ref().filter(|_| launch.joins_shared());
        let args: Vec<String> = self.args.iter().map(|arg| quoted(arg)).collect();
        let mut set = |key: &str, value: String| {
            launch.config.push((format!("mcp_servers.{}.{key}", self.name), value));
        };
        set("command", quoted(&self.program.to_string_lossy()));
        set("args", format!("[{}]", args.join(", ")));
        set("tool_timeout_sec", LONGEST_CALL.as_secs().to_string());
        set("default_tools_approval_mode", quoted("approve"));
        if let Some((name, value)) = proof {
            set(&format!("env.{name}"), quoted(value));
        }
        for tool in &self.asked {
            set(&format!("tools.{tool}.approval_mode"), quoted("prompt"));
        }
    }

    pub(crate) fn for_acp(&self) -> ide_acp::mcp::McpServerSpec {
        ide_acp::mcp::McpServerSpec {
            name: self.name.clone(),
            transport: ide_acp::mcp::McpTransport::Stdio,
            command: self.program.to_string_lossy().into_owned(),
            args: self.args.clone(),
            url: String::new(),
            env: Vec::new(),
            headers: Vec::new(),
            origin: ide_acp::mcp::McpOrigin::User,
            enabled: true,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn server() -> ToolServer {
        ToolServer {
            name: "app".into(),
            program: "/Data Folder/ide-mcp".into(),
            args: vec!["--thread".into(), "t\"1".into()],
            unasked: vec!["workspaces".into()],
            asked: vec!["rename_symbol".into()],
            proof: Some(("PROOF".into(), "s3cret".into())),
            known: None,
        }
    }

    #[test]
    fn claude_gets_the_server_and_runs_only_the_tools_the_app_answers_for_unasked() {
        let mut launch = ide_claude::Launch::new("/bin/claude", Vec::new(), "/work");
        server().hand_to_claude(&mut launch);
        let config = launch.mcp_config.expect("handed over");
        assert_eq!(config["mcpServers"]["app"]["command"], "/Data Folder/ide-mcp");
        assert_eq!(launch.allowed_tools, ["mcp__app__workspaces"]);
    }

    #[test]
    fn codex_gets_it_as_overrides_of_its_configuration() {
        let mut launch = ide_codex::Launch::new("/bin/codex", Vec::new(), "/work");
        server().hand_to_codex(&mut launch);
        let args = launch.args();
        for expected in [
            r#"mcp_servers.app.command="/Data Folder/ide-mcp""#,
            r#"mcp_servers.app.args=["--thread", "t\"1"]"#,
            r#"mcp_servers.app.default_tools_approval_mode="approve""#,
            r#"mcp_servers.app.tools.rename_symbol.approval_mode="prompt""#,
        ] {
            assert!(args.iter().any(|arg| arg == expected), "{expected} in {args:?}");
        }
        assert!(
            args.iter().all(|arg| !arg.contains("s3cret")),
            "no argument tells the proof"
        );
    }

    #[test]
    fn only_codexs_shared_server_gets_the_proof() {
        let config = |shared: bool| {
            let mut launch = ide_codex::Launch::new("/bin/codex", Vec::new(), "/work");
            launch.trusted = true;
            launch.shared = shared;
            server().hand_to_codex(&mut launch);
            launch.config
        };
        let proof = ("mcp_servers.app.env.PROOF".to_owned(), r#""s3cret""#.to_owned());
        assert!(config(true).contains(&proof));
        assert!(!config(false).contains(&proof));
        let crossed = serde_json::to_string(&server()).expect("serializes");
        assert!(!crossed.contains("s3cret"), "{crossed}");
    }
}
