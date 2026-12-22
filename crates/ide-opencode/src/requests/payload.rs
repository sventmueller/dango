//! The parts of a `permission.asked` event's data and of a `Form.Info` the requests read, named as the schema names
//! them; every field is lenient (`ide_agent_core::json`). A permission's `metadata` stays [`Value`]: the schema
//! allows any object there, and the entry shows it as the tool's input as it came.

use ide_agent_core::json::{Each, List, lenient, object, raw};
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Default, Deserialize)]
pub(crate) struct PermissionAsked {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) action: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) message: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) resources: Each<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) save: Each<String>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) source: Source,
    #[serde(default, deserialize_with = "raw")]
    pub(crate) metadata: Option<Value>,
}

/// The tool call a permission is about.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Source {
    #[serde(default, rename = "messageID", deserialize_with = "lenient")]
    pub(crate) message_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct Form {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) title: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) fields: List<FormField>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) metadata: FormMetadata,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct FormMetadata {
    #[serde(default, deserialize_with = "object")]
    pub(crate) tool: ToolCall,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ToolCall {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct FormField {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) key: Option<String>,
    #[serde(default, rename = "type", deserialize_with = "lenient")]
    pub(crate) kind: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) title: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) description: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) url: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) hidden: bool,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) options: List<FormOption>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct FormOption {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) value: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) label: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) description: Option<String>,
}

#[cfg(test)]
mod tests {
    use ide_agent_core::json::read;
    use serde_json::json;

    use super::*;

    #[test]
    fn a_permission_reads_whole_and_partial() {
        let full: PermissionAsked = read(&json!({"id": "per_1", "action": "shell", "message": "m",
            "resources": ["a", 1, "b"], "save": ["a *"], "source": {"messageID": "msg", "id": "call"},
            "metadata": {"command": "a"}}));
        assert_eq!(full.resources.valid().collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(full.save.valid().collect::<Vec<_>>(), ["a *"]);
        assert_eq!(
            (full.source.message_id.as_deref(), full.source.id.as_deref()),
            (Some("msg"), Some("call"))
        );
        assert_eq!(full.metadata, Some(json!({"command": "a"})));
        let odd: PermissionAsked = read(&json!({"id": 1, "resources": "a", "source": ["msg", "call"],
            "metadata": null}));
        assert_eq!((odd.id, odd.resources.valid().count()), (None, 0));
        assert!(odd.source.message_id.is_none() && odd.source.id.is_none());
        assert_eq!(odd.metadata, Some(Value::Null), "a metadata of null is kept");
        assert_eq!(read::<PermissionAsked>(&json!({})).metadata, None);
    }

    #[test]
    fn a_form_reads_whole_and_partial() {
        let form: Form = read(
            &json!({"id": "frm_1", "title": "T", "metadata": {"tool": {"id": "call"}},
            "fields": [{"key": "k", "type": "string", "hidden": true, "url": "u",
                "options": [{"value": "v", "label": "L", "description": "d"}, "w", {"label": "x"}]}, 3]}),
        );
        assert_eq!(form.metadata.tool.id.as_deref(), Some("call"));
        assert_eq!(form.fields.len(), 2);
        let field = &form.fields[0];
        assert_eq!(
            (field.key.as_deref(), field.kind.as_deref(), field.hidden),
            (Some("k"), Some("string"), true)
        );
        assert_eq!(field.url.as_deref(), Some("u"));
        let values: Vec<_> = field.options.iter().map(|o| o.value.as_deref()).collect();
        assert_eq!(values, [Some("v"), None, None]);
        assert_eq!(
            form.fields[1].key, None,
            "a field of another type reads as one without a key"
        );
        let odd: Form = read(&json!({"id": "frm_1", "fields": {"key": "k"}, "metadata": {"tool": "call"}}));
        assert!(odd.fields.is_empty() && odd.metadata.tool.id.is_none());
        let hidden: Form = read(&json!({"fields": [{"key": "k", "hidden": "yes", "options": {}}]}));
        assert!(!hidden.fields[0].hidden && hidden.fields[0].options.is_empty());
    }
}
