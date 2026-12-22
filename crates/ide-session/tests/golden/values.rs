use ide_agent_core::{AgentError, ErrorKind};
use ide_session::manage::model::{PluginStep, ReviewTarget};
use ide_session::turn::Outcome;
use ide_session::{AnswerError, Delivery, PathKind, PermissionReply, RemoteControl, SendError};
use serde_json::json;

pub(crate) fn permission_replies() -> Vec<(&'static str, PermissionReply)> {
    samples!(PermissionReply {
        "option": PermissionReply::Option(_) => PermissionReply::Option(2),
        "allow": PermissionReply::Allow { .. } => PermissionReply::Allow {
            input: Some(json!({"command": "open-valve 3"})),
            always: vec![0, 1],
        },
        "deny": PermissionReply::Deny { .. } => PermissionReply::Deny {
            reason: Some("not the roses".into()),
            stop: true,
        },
        "dismiss": PermissionReply::Dismiss => PermissionReply::Dismiss,
    })
}

pub(crate) fn deliveries() -> Vec<(&'static str, Delivery)> {
    samples!(Delivery {
        "waiting": Delivery::Waiting => Delivery::Waiting,
        "sent": Delivery::Sent(_) => Delivery::Sent(Some("m-7".into())),
        "refused": Delivery::Refused(_) => Delivery::Refused("the agent is busy".into()),
        "cancelled": Delivery::Cancelled => Delivery::Cancelled,
        "unknown": Delivery::Unknown => Delivery::Unknown,
    })
}

pub(crate) fn send_errors() -> Vec<(&'static str, SendError)> {
    samples!(SendError {
        "ended": SendError::Ended => SendError::Ended,
        "no_schema": SendError::NoSchema(_) => SendError::NoSchema(PathKind::OpenCode),
        "refused": SendError::Refused(_) => SendError::Refused("the agent is busy".into()),
        "full": SendError::Full => SendError::Full,
    })
}

pub(crate) fn answer_errors() -> Vec<(&'static str, AnswerError)> {
    samples!(AnswerError {
        "no_request": AnswerError::NoRequest(_) => AnswerError::NoRequest("q-1".into()),
        "path": AnswerError::Path(_) => AnswerError::Path(AgentError::new(ErrorKind::Timeout, "no answer in time")),
    })
}

pub(crate) fn remote_controls() -> Vec<(&'static str, RemoteControl)> {
    samples!(RemoteControl {
        "unavailable": RemoteControl::Unavailable => RemoteControl::Unavailable,
        "off": RemoteControl::Off => RemoteControl::Off,
        "connecting": RemoteControl::Connecting => RemoteControl::Connecting,
        "connected": RemoteControl::Connected(_) => RemoteControl::Connected("https://claude.ai/code/s-1".into()),
        "failed": RemoteControl::Failed(_) => RemoteControl::Failed("no connection".into()),
        "taken": RemoteControl::Taken(_) => RemoteControl::Taken("another app holds it".into()),
    })
}

pub(crate) fn outcomes() -> Vec<(&'static str, Outcome)> {
    samples!(Outcome {
        "succeeded": Outcome::Succeeded => Outcome::Succeeded,
        "failed": Outcome::Failed(_) => Outcome::Failed("the model is overloaded".into()),
        "cancelled": Outcome::Cancelled => Outcome::Cancelled,
        "connection_lost": Outcome::ConnectionLost => Outcome::ConnectionLost,
    })
}

pub(crate) fn review_targets() -> Vec<(&'static str, ReviewTarget)> {
    samples!(ReviewTarget {
        "uncommitted": ReviewTarget::Uncommitted => ReviewTarget::Uncommitted,
        "base_branch": ReviewTarget::BaseBranch(_) => ReviewTarget::BaseBranch("main".into()),
        "commit": ReviewTarget::Commit { .. } => ReviewTarget::Commit {
            sha: "0123456789abcdef0123456789abcdef01234567".into(),
            title: Some("Water the beds".into()),
        },
        "custom": ReviewTarget::Custom(_) => ReviewTarget::Custom("look at the valves".into()),
    })
}

pub(crate) fn plugin_steps() -> Vec<(&'static str, PluginStep)> {
    samples!(PluginStep {
        "done": PluginStep::Done => PluginStep::Done,
        "note": PluginStep::Note(_) => PluginStep::Note("restart the session to use it".into()),
        "confirm": PluginStep::Confirm { .. } => PluginStep::Confirm {
            command: "npm install".into(),
            sha256: "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08".into(),
        },
    })
}
