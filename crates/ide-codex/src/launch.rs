//! How Codex is started and which settings its thread opens with.

use std::path::PathBuf;
use std::process::{Command, Stdio};

use ide_remote::path_map::PathMap;
use serde_json::{Value, json};

/// When Codex asks before it runs a command or changes a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApprovalPolicy {
    /// Asks before anything that is not known to be safe.
    Untrusted,
    /// Codex decides when to ask, such as when a command needs to leave the sandbox.
    OnRequest,
    /// Never asks; what the sandbox refuses fails.
    Never,
}

impl ApprovalPolicy {
    /// The protocol's name.
    pub fn wire(self) -> &'static str {
        match self {
            ApprovalPolicy::Untrusted => "untrusted",
            ApprovalPolicy::OnRequest => "on-request",
            ApprovalPolicy::Never => "never",
        }
    }

    /// The policy the protocol names `name`; the granular object form has no counterpart here.
    pub fn from_wire(name: &str) -> Option<ApprovalPolicy> {
        [
            ApprovalPolicy::Untrusted,
            ApprovalPolicy::OnRequest,
            ApprovalPolicy::Never,
        ]
        .into_iter()
        .find(|p| p.wire() == name)
    }
}

/// What the commands Codex runs may touch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SandboxMode {
    /// Read anything, write nothing.
    ReadOnly,
    /// Write within the project folder.
    WorkspaceWrite,
    /// No sandbox.
    DangerFullAccess,
}

impl SandboxMode {
    /// The protocol's name in `thread/start` and in `config.toml`.
    pub fn wire(self) -> &'static str {
        match self {
            SandboxMode::ReadOnly => "read-only",
            SandboxMode::WorkspaceWrite => "workspace-write",
            SandboxMode::DangerFullAccess => "danger-full-access",
        }
    }

    /// The mode the protocol names `name`.
    pub fn from_wire(name: &str) -> Option<SandboxMode> {
        [
            SandboxMode::ReadOnly,
            SandboxMode::WorkspaceWrite,
            SandboxMode::DangerFullAccess,
        ]
        .into_iter()
        .find(|m| m.wire() == name)
    }

    /// The mode a `SandboxPolicy` object of a response stands for, such as `{"type": "workspaceWrite"}`.
    pub fn from_policy(policy: &Value) -> Option<SandboxMode> {
        SandboxMode::from_kind(
            ide_agent_core::json::read::<crate::protocol::SandboxPolicy>(policy)
                .kind
                .as_deref(),
        )
    }

    /// The mode a `SandboxPolicy` of the `type` `kind` stands for.
    pub(crate) fn from_kind(kind: Option<&str>) -> Option<SandboxMode> {
        match kind? {
            "readOnly" => Some(SandboxMode::ReadOnly),
            "workspaceWrite" => Some(SandboxMode::WorkspaceWrite),
            "dangerFullAccess" => Some(SandboxMode::DangerFullAccess),
            _ => None,
        }
    }

    /// The `sandboxPolicy` object `turn/start` takes, which unlike `thread/start` does not accept the mode's name.
    pub fn policy(self) -> Value {
        match self {
            SandboxMode::ReadOnly => json!({"type": "readOnly"}),
            SandboxMode::WorkspaceWrite => json!({"type": "workspaceWrite"}),
            SandboxMode::DangerFullAccess => json!({"type": "dangerFullAccess"}),
        }
    }
}

/// Everything needed to start Codex and open its thread.
#[derive(Debug, Clone, PartialEq)]
pub struct Launch {
    /// The name shown in the activity view.
    pub name: String,
    /// The `codex` executable.
    pub program: PathBuf,
    /// Its whole environment: the login shell's (E10, E23).
    pub env: Vec<(String, String)>,
    /// The project folder the thread works in.
    pub cwd: PathBuf,
    /// The paths of a workspace on another machine, where the agent runs; none on this Mac.
    pub there: Option<PathMap>,
    /// The model to start with; Codex's configured one when `None`.
    pub model: Option<String>,
    /// The reasoning effort to start with, such as `high`.
    pub effort: Option<String>,
    /// When Codex asks.
    pub approval: Option<ApprovalPolicy>,
    /// What its commands may touch.
    pub sandbox: Option<SandboxMode>,
    /// Codex's id of a thread to resume instead of starting a new one.
    pub resume: Option<String>,
    /// The release `version::probe` already read for this program; the handshake reads it itself when `None`.
    pub version: Option<crate::version::Version>,
    /// `-c key=value` overrides of `config.toml`, the value in TOML.
    pub config: Vec<(String, String)>,
    /// Whether the workspace is trusted (E22); the project folder's trust level is passed either way, so only a
    /// trusted one loads its `.codex/` configuration, hooks and MCP servers.
    pub trusted: bool,
    /// Whether the session joins Codex's shared app-server, the daemon Remote Control reaches (E148), through
    /// `codex app-server proxy` instead of starting a server of its own; only a trusted workspace does, since the
    /// daemon keeps its own configuration.
    pub shared: bool,
    /// The bounds of a work order's session; with them the session never joins the shared server (E193), the
    /// approval policy and the sandbox give way to them, and their overrides come after `config`.
    #[cfg(feature = "orders")]
    pub confinement: Option<crate::order::Confinement>,
}

impl Launch {
    /// `program` in `cwd` with the login shell's environment `env`, with Codex's own settings.
    pub fn new(program: impl Into<PathBuf>, env: Vec<(String, String)>, cwd: impl Into<PathBuf>) -> Launch {
        Launch {
            name: "Codex".into(),
            program: program.into(),
            env,
            cwd: cwd.into(),
            there: None,
            model: None,
            effort: None,
            approval: None,
            sandbox: None,
            resume: None,
            version: None,
            config: Vec::new(),
            trusted: false,
            shared: false,
            #[cfg(feature = "orders")]
            confinement: None,
        }
    }

    /// Whether a work order's bounds confine the session.
    #[cfg(feature = "orders")]
    pub(crate) fn confined(&self) -> bool {
        self.confinement.is_some()
    }

    /// Whether a work order's bounds confine the session.
    #[cfg(not(feature = "orders"))]
    pub(crate) fn confined(&self) -> bool {
        false
    }

    /// The overrides after `config`: the bounds of a work order with its untrusted folders, else the trust level.
    #[cfg(feature = "orders")]
    fn last_overrides(&self) -> Vec<(String, String)> {
        match &self.confinement {
            Some(bounds) => bounds.overrides(&self.cwd),
            None => vec![self.trust()],
        }
    }

    /// The overrides after `config`: the trust level.
    #[cfg(not(feature = "orders"))]
    fn last_overrides(&self) -> Vec<(String, String)> {
        vec![self.trust()]
    }

    /// Whether the session goes through `codex app-server proxy` to the shared server: the shared daemon uses its own
    /// configuration, so it cannot enforce this launch's trust override or a work order's bounds.
    pub fn joins_shared(&self) -> bool {
        self.shared && self.trusted && !self.confined()
    }

    /// The folder as the agent's machine names it.
    pub(crate) fn folder(&self) -> PathBuf {
        let there = self.there.as_ref().and_then(|map| map.to_there(&self.cwd));
        there.unwrap_or_else(|| self.cwd.clone())
    }

    /// The `-c` override of the project folder's trust level, an inline table since a dotted `-c` path is split at
    /// every dot.
    fn trust(&self) -> (String, String) {
        let level = if self.trusted { "trusted" } else { "untrusted" };
        let folder = toml_string(&self.folder().to_string_lossy());
        (
            "projects".into(),
            format!("{{ {folder} = {{ trust_level = \"{level}\" }} }}"),
        )
    }

    /// The arguments: the app-server on stdio, which is its default transport, and the overrides, the trust level
    /// last so that `config` cannot change it.
    pub fn args(&self) -> Vec<String> {
        if self.joins_shared() {
            return vec!["app-server".into(), "proxy".into()];
        }
        let mut args = vec!["app-server".to_string()];
        for (key, value) in self.config.iter().chain(&self.last_overrides()) {
            args.push("-c".into());
            args.push(format!("{key}={value}"));
        }
        args
    }

    /// The command that starts the app-server with its pipes open.
    pub fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command
            .args(self.args())
            .env_clear()
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .current_dir(&self.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    /// The parameters of `thread/start`, or of `thread/resume` for the thread `resume`, for the release `version`.
    pub(crate) fn open_params(&self, version: crate::Version, resume: Option<&str>) -> Value {
        let mut params = json!({"cwd": self.folder().to_string_lossy()});
        if crate::version::offers(crate::version::Feature::ApprovalsReviewer, version) {
            // Unset, Codex 0.175 and later hand approvals of eligible OpenAI sessions to its own reviewer agent.
            params["approvalsReviewer"] = json!("user");
        }
        match resume {
            Some(id) => params["threadId"] = json!(id),
            // Code mode reports a command its sandbox refused only among the raw items (`mapping::code_mode`).
            None => params["experimentalRawEvents"] = json!(true),
        }
        if let Some(model) = &self.model {
            params["model"] = json!(model);
        }
        if let Some(approval) = self.approval {
            params["approvalPolicy"] = json!(approval.wire());
        }
        if let Some(sandbox) = self.sandbox {
            params["sandbox"] = json!(sandbox.wire());
        }
        if let Some(effort) = &self.effort {
            params["config"] = json!({"model_reasoning_effort": effort});
        }
        #[cfg(feature = "orders")]
        if let Some(bounds) = &self.confinement {
            bounds.bound_open(&mut params);
        }
        params
    }
}

/// `text` as a TOML basic string.
pub(crate) fn toml_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_go_where_each_request_takes_them() {
        let mut launch = Launch::new("/bin/codex", vec![("PATH".into(), "/bin".into())], "/work");
        launch.config.push(("model_verbosity".into(), "\"low\"".into()));
        assert_eq!(launch.args()[..3], ["app-server", "-c", "model_verbosity=\"low\""]);
        assert_eq!(
            launch.open_params(crate::TESTED, launch.resume.as_deref()),
            json!({"cwd": "/work", "experimentalRawEvents": true, "approvalsReviewer": "user"})
        );
        launch.model = Some("gpt-5.5".into());
        launch.effort = Some("high".into());
        launch.approval = Some(ApprovalPolicy::OnRequest);
        launch.sandbox = Some(SandboxMode::WorkspaceWrite);
        launch.resume = Some("thr_1".into());
        assert_eq!(
            launch.open_params(crate::TESTED, launch.resume.as_deref()),
            json!({"cwd": "/work", "threadId": "thr_1", "model": "gpt-5.5", "approvalPolicy": "on-request",
                   "sandbox": "workspace-write", "config": {"model_reasoning_effort": "high"},
                   "approvalsReviewer": "user"})
        );
        assert_eq!(SandboxMode::WorkspaceWrite.policy(), json!({"type": "workspaceWrite"}));
        assert_eq!(
            SandboxMode::from_policy(&json!({"type": "readOnly", "networkAccess": false})),
            Some(SandboxMode::ReadOnly)
        );
        assert_eq!(ApprovalPolicy::from_wire("on-request"), Some(ApprovalPolicy::OnRequest));
        assert_eq!(ApprovalPolicy::from_wire("on-failure"), None);
    }

    #[test]
    fn an_untrusted_workspace_marks_its_folder_untrusted_after_every_other_override() {
        let mut launch = Launch::new("/bin/codex", Vec::new(), "/work/sh\"op.v2");
        launch.config.push(("projects".into(), "{}".into()));
        let args = launch.args();
        assert_eq!(
            args.last().map(String::as_str),
            Some(r#"projects={ "/work/sh\"op.v2" = { trust_level = "untrusted" } }"#),
            "{args:?}"
        );
        launch.trusted = true;
        assert_eq!(
            launch.args().last().map(String::as_str),
            Some(r#"projects={ "/work/sh\"op.v2" = { trust_level = "trusted" } }"#)
        );
    }
}
