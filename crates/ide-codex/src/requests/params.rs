//! The parameters of the server's requests that are read by name, named as the schema names them. Every field is
//! lenient: one of another type reads as missing, and unknown fields are skipped (`ide_agent_core::json`).

use ide_agent_core::json::{Each, Entries, List, lenient, object, raw, there};
use serde::Deserialize;
use serde_json::Value;

/// `item/commandExecution/requestApproval` and `item/permissions/requestApproval`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Approval {
    #[serde(default, deserialize_with = "lenient")]
    pub(super) kind: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(super) proposed_execpolicy_amendment: Option<Vec<String>>,
    #[serde(default, deserialize_with = "lenient")]
    pub(super) network_approval_context: Option<NetworkContext>,
    /// Passed back as they came when they are granted; `Some` once they are there, even as `null`.
    #[serde(default, deserialize_with = "raw")]
    pub(super) permissions: Option<Value>,
}

/// What a command wants to reach through Codex' managed network; such a request may come without a command.
#[derive(Debug, Deserialize)]
pub(super) struct NetworkContext {
    pub(super) host: String,
    /// `http`, `https`, `socks5Tcp` or `socks5Udp`.
    pub(super) protocol: String,
}

/// `item/tool/requestUserInput`.
#[derive(Debug, Default, Deserialize)]
pub(super) struct UserInput {
    #[serde(default, deserialize_with = "lenient")]
    pub(super) questions: List<UserQuestion>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct UserQuestion {
    #[serde(default, deserialize_with = "lenient")]
    pub(super) id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(super) question: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(super) header: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(super) options: List<UserOption>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct UserOption {
    #[serde(default, deserialize_with = "lenient")]
    pub(super) label: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(super) description: Option<String>,
}

/// `mcpServer/elicitation/request`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Elicitation {
    #[serde(default, deserialize_with = "lenient")]
    pub(super) mode: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(super) message: Option<String>,
    #[serde(default, deserialize_with = "object")]
    pub(super) requested_schema: RequestedSchema,
}

/// The JSON schema of an elicitation's form.
#[derive(Debug, Default, Deserialize)]
pub(super) struct RequestedSchema {
    #[serde(default, deserialize_with = "lenient")]
    pub(super) properties: Entries<FieldSchema>,
    #[serde(default, deserialize_with = "lenient")]
    pub(super) required: Each<String>,
}

/// The schema of one field of the form.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct FieldSchema {
    #[serde(default, deserialize_with = "lenient")]
    pub(super) description: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(super) title: Option<String>,
    #[serde(default, rename = "type", deserialize_with = "lenient")]
    pub(super) kind: Option<String>,
    /// `Some` once it is there, even as no list, which leaves `oneOf` unread.
    #[serde(default, rename = "enum", deserialize_with = "there")]
    pub(super) values: Option<Each<String>>,
    /// The labels of `enum`'s values in their places.
    #[serde(default, deserialize_with = "lenient")]
    pub(super) enum_names: Each<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(super) one_of: List<Titled>,
    #[serde(default, deserialize_with = "object")]
    pub(super) items: ItemsSchema,
    /// The value the field takes when it is left out, of the field's own type; `None` also for `null`.
    #[serde(default)]
    pub(super) default: Option<Value>,
}

/// The schema of an array field's elements.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ItemsSchema {
    /// `None` unless it is an array.
    #[serde(default, deserialize_with = "lenient")]
    pub(super) any_of: Option<List<Titled>>,
    #[serde(default, rename = "enum", deserialize_with = "lenient")]
    pub(super) values: Each<String>,
}

/// A value of a choice with its label, as `oneOf` and `anyOf` list them.
#[derive(Debug, Default, Deserialize)]
pub(super) struct Titled {
    #[serde(default, rename = "const", deserialize_with = "lenient")]
    pub(super) value: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(super) title: Option<String>,
}

#[cfg(test)]
mod tests {
    use ide_agent_core::json::read;
    use serde_json::json;

    use super::*;

    #[test]
    fn approvals_keep_their_permissions_as_they_came() {
        let full: Approval = read(
            &json!({"kind": "humanCommand", "proposedExecpolicyAmendment": ["git", "push"],
            "permissions": {"network": true}}),
        );
        assert_eq!(full.kind.as_deref(), Some("humanCommand"));
        assert_eq!(
            full.proposed_execpolicy_amendment,
            Some(vec!["git".into(), "push".into()])
        );
        assert_eq!(full.permissions, Some(json!({"network": true})));
        let odd: Approval = read(&json!({"kind": 1, "proposedExecpolicyAmendment": ["git", 2], "permissions": null}));
        assert_eq!((odd.kind, odd.proposed_execpolicy_amendment), (None, None));
        assert_eq!(odd.permissions, Some(Value::Null));
        assert_eq!(read::<Approval>(&json!({})).permissions, None);
    }

    #[test]
    fn questions_and_their_options_read_whole_or_in_part() {
        let input: UserInput = read(&json!({"questions": [
            {"id": "q", "question": "Which?", "header": "H", "options": [{"label": "A", "description": "a"}, "B",
                {"description": "no label"}]},
            "not a question", {"id": 3, "options": "none"}]}));
        let first = &input.questions[0];
        assert_eq!(
            (first.id.as_deref(), first.question.as_deref()),
            (Some("q"), Some("Which?"))
        );
        assert_eq!(first.header.as_deref(), Some("H"));
        let labels: Vec<_> = first.options.iter().map(|o| o.label.as_deref()).collect();
        assert_eq!(labels, [Some("A"), None, None]);
        assert_eq!(first.options[0].description.as_deref(), Some("a"));
        assert_eq!(input.questions[1].id, None);
        assert!(input.questions[2].id.is_none() && input.questions[2].options.is_empty());
        assert!(
            read::<UserInput>(&json!({"questions": {"id": "q"}}))
                .questions
                .is_empty()
        );
    }

    #[test]
    fn a_form_schema_keeps_its_fields_in_order_and_tells_a_present_enum() {
        let form: Elicitation = read(&json!({"mode": "form", "message": "Fill in", "requestedSchema": {
            "required": ["b", 1, "a"],
            "properties": {
                "b": {"type": "string", "enum": ["x", 2], "enumNames": ["X"], "default": "x"},
                "a": {"title": "A", "description": "the a", "enum": null, "oneOf": [{"const": "c", "title": "C"}],
                    "default": null},
                "c": {"type": "array", "items": {"anyOf": [{"const": "v"}, 5]}},
                "d": {"type": "array", "items": {"anyOf": "no", "enum": ["e"]}},
                "e": "no schema"}}}));
        assert_eq!(
            (form.mode.as_deref(), form.message.as_deref()),
            (Some("form"), Some("Fill in"))
        );
        let schema = &form.requested_schema;
        assert_eq!(schema.required.0, [Some("b".into()), None, Some("a".into())]);
        assert_eq!(schema.properties.keys().collect::<Vec<_>>(), ["b", "a", "c", "d", "e"]);
        let b = schema.properties.get("b").unwrap();
        assert_eq!(
            b.values.as_ref().map(|v| v.0.clone()),
            Some(vec![Some("x".into()), None])
        );
        assert_eq!(b.enum_names.0, [Some("X".into())]);
        assert_eq!(b.default, Some(json!("x")));
        let a = schema.properties.get("a").unwrap();
        assert_eq!(a.values, Some(Each::default()), "a null enum is there");
        assert_eq!(a.one_of[0].value.as_deref(), Some("c"));
        assert_eq!((a.default.as_ref(), a.title.as_deref()), (None, Some("A")));
        let c = schema.properties.get("c").unwrap();
        let any: Vec<_> = c
            .items
            .any_of
            .as_ref()
            .unwrap()
            .iter()
            .map(|t| t.value.as_deref())
            .collect();
        assert_eq!(any, [Some("v"), None]);
        let d = schema.properties.get("d").unwrap();
        assert!(d.items.any_of.is_none());
        assert_eq!(d.items.values.0, [Some("e".into())]);
        let e = schema.properties.get("e").unwrap();
        assert!(e.kind.is_none() && e.values.is_none() && e.default.is_none());
        let shapeless: Elicitation = read(&json!({"requestedSchema": {"properties": [], "required": "a"}}));
        assert!(shapeless.requested_schema.properties.0.is_empty() && shapeless.requested_schema.required.0.is_empty());
    }
}
