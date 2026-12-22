//! The parts of the session's answers and events it reads itself, named as the schema names them; every field is
//! lenient (`ide_agent_core::json`). What it passes on to the mapper, such as a form or a `Session.Info`, stays
//! [`Value`], which the mapper reads into its own types.

use ide_agent_core::json::{lenient, object, raw};
use serde::Deserialize;
use serde_json::Value;

use crate::json::Object;

/// The head of a `Session.Info`.
#[derive(Debug, Default, Deserialize)]
pub(super) struct SessionHead {
    /// Kept as it came: a session counts as named once it has an id, of whatever type.
    #[serde(default, deserialize_with = "raw")]
    pub(super) id: Option<Value>,
    #[serde(default, deserialize_with = "lenient")]
    pub(super) title: Option<String>,
}

impl SessionHead {
    /// The id when it is a string.
    pub(super) fn id(&self) -> Option<&str> {
        self.id.as_ref().and_then(Value::as_str)
    }
}

/// The line `{"url":"http://127.0.0.1:<port>"}` the server writes once it listens.
#[derive(Debug, Default, Deserialize)]
pub(super) struct AddressLine {
    #[serde(default, deserialize_with = "lenient")]
    pub(super) url: Option<String>,
}

/// The fields of an event's `data` the session reads before the mapper does; which of them an event carries depends
/// on its type.
#[derive(Debug, Default, Deserialize)]
pub(super) struct EventFields {
    #[serde(default, rename = "sessionID", deserialize_with = "lenient")]
    pub(super) session_id: Option<String>,
    #[serde(default, rename = "requestID", deserialize_with = "lenient")]
    pub(super) request_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(super) id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(super) reply: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(super) server: Option<String>,
    #[serde(default, rename = "inboxID", deserialize_with = "lenient")]
    pub(super) inbox_id: Option<String>,
    #[serde(default, deserialize_with = "object")]
    pub(super) item: InboxItem,
    /// A `form.created` event's `Form.Info`, `null` when it is no object.
    #[serde(default, deserialize_with = "object")]
    pub(super) form: Value,
}

/// The message a `session.inbox.enqueued` event names.
#[derive(Debug, Default, Deserialize)]
pub(super) struct InboxItem {
    #[serde(default, rename = "type", deserialize_with = "lenient")]
    pub(super) kind: Option<String>,
}

/// The `data` of a prompt's answer, which names the message it made.
#[derive(Debug, Default, Deserialize)]
pub(super) struct Prompted {
    #[serde(default, deserialize_with = "lenient")]
    pub(super) id: Option<String>,
}

/// A `UsageLimits.Info`, read only for whether it has an OpenCode Go subscription's meters.
#[derive(Debug, Default, Deserialize)]
pub(super) struct UsageLimits {
    #[serde(default, deserialize_with = "object")]
    pub(super) go: Option<Object>,
}

#[cfg(test)]
mod tests {
    use ide_agent_core::json::read;
    use serde_json::json;

    use super::*;

    #[test]
    fn a_session_counts_as_named_by_an_id_of_any_type() {
        let head: SessionHead = read(&json!({"id": "ses_1", "title": "T"}));
        assert_eq!((head.id(), head.title.as_deref()), (Some("ses_1"), Some("T")));
        let odd: SessionHead = read(&json!({"id": null, "title": 1}));
        assert!(odd.id.is_some());
        assert_eq!((odd.id(), odd.title.as_deref()), (None, None));
        assert!(read::<SessionHead>(&json!({"title": "T"})).id.is_none());
        assert!(read::<SessionHead>(&json!(["ses_1"])).id.is_none());
    }

    #[test]
    fn event_fields_read_whole_and_partial() {
        let fields: EventFields = read(&json!({"sessionID": "s", "requestID": "r", "id": "i", "reply": "once",
            "server": "docs", "form": {"id": "frm_1"}}));
        assert_eq!(fields.session_id.as_deref(), Some("s"));
        assert_eq!(
            (fields.request_id.as_deref(), fields.id.as_deref()),
            (Some("r"), Some("i"))
        );
        assert_eq!(
            (fields.reply.as_deref(), fields.server.as_deref()),
            (Some("once"), Some("docs"))
        );
        assert_eq!(fields.form, json!({"id": "frm_1"}));
        let odd: EventFields = read(&json!({"sessionID": 1, "reply": true, "form": ["frm_1"], "item": "user"}));
        assert_eq!((odd.session_id, odd.reply, odd.form), (None, None, Value::Null));
        assert_eq!(odd.item.kind, None);
        let inbox: EventFields = read(&json!({"inboxID": "in_1", "item": {"type": "user"}}));
        assert_eq!(
            (inbox.inbox_id.as_deref(), inbox.item.kind.as_deref()),
            (Some("in_1"), Some("user"))
        );
        let prompted = |answer: Value| read::<crate::json::Data<Prompted>>(&answer).data.id;
        assert_eq!(prompted(json!({"data": {"id": "msg_1"}})).as_deref(), Some("msg_1"));
        assert_eq!(prompted(json!({"data": ["msg_1"]})), None);
        assert_eq!(prompted(json!({"data": {"id": 1}})), None);
    }

    #[test]
    fn only_an_object_counts_as_a_subscription() {
        assert!(read::<UsageLimits>(&json!({"go": {}})).go.is_some());
        assert!(read::<UsageLimits>(&json!({"go": true})).go.is_none());
        assert!(read::<UsageLimits>(&json!({"go": null})).go.is_none());
        assert_eq!(
            read::<AddressLine>(&json!({"url": "http://a"})).url.as_deref(),
            Some("http://a")
        );
        assert_eq!(read::<AddressLine>(&json!({"url": 1})).url, None);
    }
}
