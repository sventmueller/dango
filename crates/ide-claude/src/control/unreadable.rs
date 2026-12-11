//! Permission requests whose body does not fit: nulls read as missing fields, and what is still unreadable is denied.

use serde::Deserialize;
use serde_json::Value;

use super::{AnswerFrame, PermissionAnswer, PermissionAsk};

/// A field the CLI may send as null, read as its default.
pub(super) fn null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// What the CLI is told when the app could not read its permission request for tool call `tool_use_id`.
pub(crate) fn unreadable_ask_payload(tool_use_id: &str) -> Value {
    let ask = PermissionAsk {
        tool_use_id: tool_use_id.to_string(),
        ..PermissionAsk::default()
    };
    PermissionAnswer::Deny {
        message: "The permission request could not be read, so it was denied.".into(),
        interrupt: false,
    }
    .payload(&ask)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::Incoming;
    use super::*;

    #[test]
    fn nulls_in_a_permission_request_read_as_missing() {
        let body = json!({"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "ls"},
            "tool_use_id": "toolu_1", "permission_suggestions": null, "suppress_always_allow_rule": null,
            "default_to_no": null, "title": null});
        let Incoming::CanUseTool(ask) = Incoming::read(&body) else {
            panic!("the request is read");
        };
        assert_eq!(ask.tool_use_id, "toolu_1");
        assert!(ask.permission_suggestions.is_empty());
    }

    #[test]
    fn an_unreadable_permission_request_is_denied_for_its_tool_call() {
        let body = json!({"subtype": "can_use_tool", "tool_name": 7, "tool_use_id": "toolu_2"});
        let Incoming::UnreadableAsk { error, tool_use_id } = Incoming::read(&body) else {
            panic!("the request is unreadable");
        };
        assert!(!error.is_empty());
        let payload = unreadable_ask_payload(&tool_use_id);
        assert_eq!(payload["behavior"], "deny");
        assert_eq!(payload["toolUseID"], "toolu_2");
    }
}
