//! The parts of OpenCode's JSON the mapper reads, named as the schema names them. Every field is lenient: one of
//! another type reads as missing, and unknown fields are skipped (`ide_agent_core::json`). A tool's input stays
//! [`Value`]: the schema allows any object there, and the card passes it on as it came.

use std::time::{Duration, SystemTime};

use ide_agent_core::json::{List, lenient, object, present};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// A number of the schema, which types its counts as `number`, as a whole one; `None` for a negative one.
pub(crate) fn whole(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| {
        let n = value.as_f64()?.round();
        Duration::try_from_secs_f64(n).ok().map(|d| d.as_secs())
    })
}

/// A count read with [`whole`]; 0 when it is none.
fn count<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
    Ok(whole(&Value::deserialize(deserializer)?).unwrap_or_default())
}

/// The time of milliseconds since 1970, else `fallback`; 0 counts as none.
pub(crate) fn at(ms: Option<f64>, fallback: SystemTime) -> SystemTime {
    ms.and_then(ide_agent_core::json::duration_ms)
        .filter(|d| !d.is_zero())
        .and_then(ide_agent_core::json::since_epoch)
        .unwrap_or(fallback)
}

/// The fields of a `V2Event`'s `data` the mapper reads; which of them an event carries depends on its type.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EventData {
    #[serde(default, rename = "sessionID", deserialize_with = "lenient")]
    pub(crate) session_id: Option<String>,
    #[serde(default, rename = "assistantMessageID", deserialize_with = "lenient")]
    pub(crate) assistant_message_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) ordinal: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) name: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) delta: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) text: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) reason: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) title: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) agent: Option<String>,
    /// A `Model.Ref`, which `ModelRef::from_json` reads.
    #[serde(default)]
    pub(crate) model: Value,
    /// A tool's input, kept as it came.
    #[serde(default)]
    pub(crate) input: Value,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) content: List<ContentPart>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) metadata: ToolMetadata,
    #[serde(default, deserialize_with = "object")]
    pub(crate) error: StructuredError,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) attempt: Option<u64>,
    #[serde(default, deserialize_with = "present")]
    pub(crate) tokens: Option<TokenUsage>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) cost: Option<f64>,
}

/// The envelope of a `V2Event`; its `data` is read by the event's type.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Envelope {
    #[serde(default, rename = "type", deserialize_with = "lenient")]
    pub(crate) kind: Option<String>,
    /// Milliseconds since 1970.
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) created: Option<f64>,
}

/// A `Session.StructuredError`.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct StructuredError {
    #[serde(default, rename = "type", deserialize_with = "lenient")]
    pub(crate) kind: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) message: Option<String>,
    /// The HTTP status of the provider's answer.
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) status: Option<u64>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) response: ErrorResponse,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ErrorResponse {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) body: Option<String>,
}

/// A stored message's error that is there and not `null`, whatever its shape.
#[derive(Debug, Default, Deserialize)]
#[serde(from = "Value")]
pub(crate) struct StoredError {
    /// Whether it is an object, as a `Session.StructuredError` is.
    pub(crate) structured: bool,
    pub(crate) error: StructuredError,
}

impl From<Value> for StoredError {
    fn from(value: Value) -> StoredError {
        StoredError {
            structured: value.is_object(),
            error: ide_agent_core::json::read(&value),
        }
    }
}

/// A part of a tool's `content`: a text, or a file by its URI.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ContentPart {
    #[serde(default, rename = "type", deserialize_with = "lenient")]
    pub(crate) kind: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) text: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) uri: Option<String>,
}

/// What a tool's `metadata` holds of what the cards show: a command's output so far and an edit's changed files.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ToolMetadata {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) output: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) files: Option<List<FileDiff>>,
}

/// A `FileDiff.Info`.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct FileDiff {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) file: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) patch: Option<String>,
}

/// A `TokenUsage.Info`.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct TokenUsage {
    #[serde(default, deserialize_with = "count")]
    pub(crate) input: u64,
    #[serde(default, deserialize_with = "count")]
    pub(crate) output: u64,
    #[serde(default, deserialize_with = "count")]
    pub(crate) reasoning: u64,
    #[serde(default, deserialize_with = "object")]
    pub(crate) cache: CacheUsage,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct CacheUsage {
    #[serde(default, deserialize_with = "count")]
    pub(crate) read: u64,
    #[serde(default, deserialize_with = "count")]
    pub(crate) write: u64,
}

/// What a `Session.Info` says of the session's work and totals.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct SessionInfo {
    #[serde(default, deserialize_with = "object")]
    pub(crate) time: SessionTime,
    #[serde(default, deserialize_with = "present")]
    pub(crate) tokens: Option<TokenUsage>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) cost: Option<f64>,
}

/// When the session last became busy and idle, in milliseconds since 1970.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct SessionTime {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) busy: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) idle: Option<f64>,
}

/// A `UsageLimits.Info`, of which only an OpenCode Go subscription has meters.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct UsageLimits {
    #[serde(default, deserialize_with = "object")]
    pub(crate) go: Option<GoMeters>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct GoMeters {
    #[serde(default, deserialize_with = "object")]
    pub(crate) rolling: Option<Meter>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) weekly: Option<Meter>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) monthly: Option<Meter>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Meter {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) percent: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) limited: bool,
    /// Milliseconds since 1970.
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) resets_at: Option<f64>,
}

/// Created and completed, in milliseconds since 1970.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Times {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) created: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) completed: Option<f64>,
}

/// A `Session.Message.Info` of the stored history; which fields it has depends on its `type`.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct StoredMessage {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
    #[serde(default, rename = "type", deserialize_with = "lenient")]
    pub(crate) kind: Option<String>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) time: Times,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) text: Option<String>,
    #[serde(default)]
    pub(crate) error: Option<StoredError>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) status: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) reason: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub(crate) tokens: Option<TokenUsage>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) outcome: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) command: Option<String>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) output: ShellOutput,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) content: List<StoredPart>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ShellOutput {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) output: Option<String>,
}

/// A part of a stored assistant message: text, reasoning or a tool call.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct StoredPart {
    #[serde(default, rename = "type", deserialize_with = "lenient")]
    pub(crate) kind: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) name: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) text: Option<String>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) time: Times,
    #[serde(default, deserialize_with = "object")]
    pub(crate) state: ToolState,
}

/// A `Session.Message.ToolState`.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ToolState {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) status: Option<String>,
    /// The tool's input, kept as it came when it is an object.
    #[serde(default, deserialize_with = "object")]
    pub(crate) input: Value,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) content: List<ContentPart>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) metadata: ToolMetadata,
    #[serde(default, deserialize_with = "object")]
    pub(crate) error: StructuredError,
}

/// The input fields of OpenCode's built-in tools the cards show; most tools have a few of them.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ToolInput {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) command: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) description: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) background: bool,
    /// Milliseconds.
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) timeout: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) path: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) file_path: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) offset: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) limit: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) content: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) old_string: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) new_string: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) replace_all: bool,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) patch_text: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) pattern: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) include: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) url: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) query: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) prompt: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) agent: Option<String>,
    /// The 1.x name of `agent`.
    #[serde(default, rename = "subagent_type", deserialize_with = "lenient")]
    pub(crate) subagent_type: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) name: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) todos: Option<List<TodoItem>>,
}

/// An item of `todowrite`'s list.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct TodoItem {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) content: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) status: Option<String>,
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use ide_agent_core::json::read;
    use serde_json::json;

    use super::*;

    #[test]
    fn event_data_reads_whole_and_partial() {
        let data: EventData = read(
            &json!({"sessionID": "s", "assistantMessageID": "m", "ordinal": 2, "id": "c",
            "input": "raw", "content": [{"type": "text", "text": "a"}, 5], "metadata": {"output": "o",
            "files": [{"file": "f", "patch": "p"}]}, "error": {"type": "provider.auth", "status": 401,
            "response": {"body": "b"}}, "tokens": null, "cost": 2, "unknown": {}}),
        );
        assert_eq!((data.session_id.as_deref(), data.ordinal), (Some("s"), Some(2)));
        assert_eq!(data.input, json!("raw"));
        assert_eq!(data.content.len(), 2);
        assert_eq!(data.content[1].text, None);
        assert_eq!(data.metadata.files.unwrap()[0].patch.as_deref(), Some("p"));
        assert_eq!(
            (data.error.status, data.error.response.body.as_deref()),
            (Some(401), Some("b"))
        );
        assert!(data.tokens.is_some(), "null tokens still count");
        assert_eq!(data.cost, Some(2.0));
        let partial: EventData = read(&json!({"ordinal": -1, "error": "x", "metadata": [1], "tokens": 3}));
        assert_eq!(partial.ordinal, None);
        assert_eq!(partial.error.message, None);
        assert_eq!(partial.metadata.output, None);
        assert_eq!(partial.tokens.unwrap().input, 0);
        assert!(read::<EventData>(&json!({})).tokens.is_none());
    }

    #[test]
    fn counts_round_and_negative_ones_are_none() {
        let usage: TokenUsage = read(&json!({"input": 1.6, "output": -3, "reasoning": "2", "cache": {"read": 4}}));
        assert_eq!(
            (usage.input, usage.output, usage.reasoning, usage.cache.read),
            (2, 0, 0, 4)
        );
    }

    #[test]
    fn a_stored_error_tells_whether_it_is_structured() {
        let message: StoredMessage = read(&json!({"id": "i", "error": "boom"}));
        assert!(!message.error.unwrap().structured);
        let message: StoredMessage = read(&json!({"id": "i", "error": {"message": "m"}}));
        assert!(message.error.unwrap().structured);
        assert!(read::<StoredMessage>(&json!({"error": null})).error.is_none());
    }

    #[test]
    fn a_stored_tool_keeps_only_an_object_as_its_input() {
        let part: StoredPart = read(&json!({"type": "tool", "state": {"input": [1], "status": "completed"}}));
        assert_eq!(part.state.input, Value::Null);
        let part: StoredPart = read(&json!({"type": "tool", "state": {"input": {"command": "ls"}}}));
        assert_eq!(part.state.input, json!({"command": "ls"}));
    }

    #[test]
    fn times_of_zero_or_past_the_clock_fall_back() {
        let fallback = UNIX_EPOCH + Duration::from_secs(1);
        assert_eq!(at(Some(0.0), fallback), fallback);
        assert_eq!(at(None, fallback), fallback);
        assert_eq!(at(Some(f64::MAX), fallback), fallback);
        assert_eq!(at(Some(2000.0), fallback), UNIX_EPOCH + Duration::from_secs(2));
    }
}
