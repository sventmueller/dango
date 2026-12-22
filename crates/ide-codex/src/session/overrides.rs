//! Settings changed since the last turn, which the next `turn/start` carries and Codex keeps from then on.

use serde_json::{Value, json};

use crate::Capabilities;
use crate::launch::{ApprovalPolicy, SandboxMode};

#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Overrides {
    pub(super) model: Option<String>,
    pub(super) effort: Option<Option<String>>,
    pub(super) approval: Option<ApprovalPolicy>,
    pub(super) sandbox: Option<SandboxMode>,
    /// The `mode` of a collaboration mode, such as `plan`.
    pub(super) collaboration: Option<String>,
}

impl Overrides {
    /// Writes the changed settings into `params`; a collaboration mode needs the model and effort in use, `model` and
    /// `effort`, as it takes precedence over both.
    pub(super) fn write(&self, params: &mut Value, model: Option<&str>, effort: Option<&str>) {
        if let Some(model) = &self.model {
            params["model"] = json!(model);
        }
        if let Some(effort) = &self.effort {
            params["effort"] = json!(effort);
        }
        if let Some(approval) = self.approval {
            params["approvalPolicy"] = json!(approval.wire());
        }
        if let Some(sandbox) = self.sandbox {
            params["sandboxPolicy"] = sandbox.policy();
        }
        if let (Some(mode), Some(model)) = (&self.collaboration, self.model.as_deref().or(model)) {
            let effort = self.effort.clone().unwrap_or_else(|| effort.map(str::to_string));
            params["collaborationMode"] = json!({"mode": mode, "settings": {
                "model": model, "reasoning_effort": effort, "developer_instructions": null}});
        }
    }

    /// Has `caps` show the settings the next turn runs with, not those the thread opened with, for what was chosen
    /// while it opened.
    pub(super) fn show(&self, caps: &mut Capabilities) {
        if let Some(model) = &self.model {
            caps.model = Some(model.clone());
        }
        if let Some(effort) = &self.effort {
            caps.effort.clone_from(effort);
        }
        if self.approval.is_some() {
            caps.approval = self.approval;
        }
        if self.sandbox.is_some() {
            caps.sandbox = self.sandbox;
        }
    }

    /// Puts back what a failed turn did not apply, unless it was changed again meanwhile.
    pub(super) fn restore(&mut self, old: Overrides) {
        self.model = self.model.take().or(old.model);
        self.effort = self.effort.take().or(old.effort);
        self.approval = self.approval.or(old.approval);
        self.sandbox = self.sandbox.or(old.sandbox);
        self.collaboration = self.collaboration.take().or(old.collaboration);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_collaboration_mode_carries_the_model_in_use_and_never_permissions() {
        let overrides = Overrides {
            sandbox: Some(SandboxMode::ReadOnly),
            collaboration: Some("plan".into()),
            ..Overrides::default()
        };
        let mut params = json!({});
        overrides.write(&mut params, Some("gpt-5.5"), Some("high"));
        assert_eq!(
            params["collaborationMode"],
            json!({"mode": "plan", "settings": {"model": "gpt-5.5", "reasoning_effort": "high",
                "developer_instructions": null}})
        );
        assert!(params.get("permissions").is_none());
        let mut unknown = json!({});
        overrides.write(&mut unknown, None, None);
        assert!(unknown.get("collaborationMode").is_none(), "settings.model is required");
        let mut restored = Overrides::default();
        restored.restore(overrides.clone());
        assert_eq!(restored, overrides);
    }

    #[test]
    fn a_mode_chosen_while_the_thread_opened_is_the_one_shown() {
        let mut caps = Capabilities::default();
        let answer = json!({"model": "gpt-5.5", "approvalPolicy": "never", "sandbox": {"type": "dangerFullAccess"}});
        caps.learn_thread(&answer);
        Overrides::default().show(&mut caps);
        assert_eq!(caps.mode(), Some("full-access"));
        let chosen = Overrides {
            approval: Some(ApprovalPolicy::OnRequest),
            sandbox: Some(SandboxMode::ReadOnly),
            effort: Some(Some("low".into())),
            ..Overrides::default()
        };
        chosen.show(&mut caps);
        assert_eq!(caps.mode(), Some("read-only"));
        assert_eq!(
            (caps.model.as_deref(), caps.effort.as_deref()),
            (Some("gpt-5.5"), Some("low"))
        );
    }
}
