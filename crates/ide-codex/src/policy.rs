//! When Codex asks, what its commands may touch, and how its configuration quotes a text.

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
