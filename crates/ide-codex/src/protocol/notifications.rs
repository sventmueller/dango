//! The parameters of the notifications the mapper reads, named as the schema names them. Every field is lenient: one
//! of another type reads as missing, and unknown fields are skipped (`ide_agent_core::json`).

use ide_agent_core::json::{List, lenient, non_null, object, present};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::Value;

use super::Item;
use crate::wire::Id;

/// The ids a notification names and the text it streams, which most notifications carry some of.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ItemDelta {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) thread_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) turn_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) item_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) delta: Option<String>,
}

/// `item/started` and `item/completed`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ItemNotification {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) turn_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) item: Option<Item>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) started_at_ms: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) completed_at_ms: Option<u64>,
}

/// The type and text of a notification's item, which a subagent's last message is read from even when it is no
/// whole [`Item`].
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ItemHead {
    #[serde(default, rename = "type", deserialize_with = "lenient")]
    pub(crate) kind: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) text: Option<String>,
}

/// A notification with an item, read for the head of that item only.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ItemHeadNotification {
    #[serde(default, deserialize_with = "object")]
    pub(crate) item: ItemHead,
}

/// `turn/started` and `turn/completed`.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct TurnNotification {
    #[serde(default, deserialize_with = "object")]
    pub(crate) turn: Turn,
}

/// A turn, as notifications and the history of `thread/resume` hold it.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Turn {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) status: Option<String>,
    #[serde(default, deserialize_with = "non_null")]
    pub(crate) error: Option<TurnError>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) duration_ms: Option<u64>,
    /// Seconds since 1970.
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) started_at: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) items: Vec<TurnItem>,
}

/// An item of a stored turn with the times it started and completed.
#[derive(Debug, Default, Deserialize)]
#[serde(from = "Value")]
pub(crate) struct TurnItem {
    pub(crate) item: Option<Item>,
    pub(crate) started_at_ms: Option<u64>,
    pub(crate) completed_at_ms: Option<u64>,
}

impl From<Value> for TurnItem {
    fn from(value: Value) -> TurnItem {
        let times: ItemNotification = ide_agent_core::json::read(&value);
        TurnItem {
            item: Item::read(&value),
            started_at_ms: times.started_at_ms,
            completed_at_ms: times.completed_at_ms,
        }
    }
}

/// A thread as `thread/resume` answers with it.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ThreadHistory {
    #[serde(default, deserialize_with = "object")]
    pub(crate) status: ThreadStatus,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) turns: List<Turn>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) name: Option<String>,
}

/// The error of a failed turn or an `error` notification.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TurnError {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) message: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) additional_details: Option<String>,
    #[serde(default)]
    pub(crate) codex_error_info: ErrorInfo,
}

/// The name of a `CodexErrorInfo`, which is a string or an object with the name as its one key.
#[derive(Debug, Default, Deserialize)]
#[serde(from = "Value")]
pub(crate) struct ErrorInfo(pub(crate) Option<String>);

impl From<Value> for ErrorInfo {
    fn from(value: Value) -> ErrorInfo {
        ErrorInfo(match value {
            Value::String(name) => Some(name),
            Value::Object(info) => info.into_iter().next().map(|(name, _)| name),
            _ => None,
        })
    }
}

/// `error`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ErrorNotification {
    #[serde(default, deserialize_with = "object")]
    pub(crate) error: TurnError,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) will_retry: bool,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) turn_id: Option<String>,
}

/// `account/login/completed`, `mcpServer/oauthLogin/completed` and `serverRequest/resolved`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Completed {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) login_id: Option<String>,
    /// The MCP server's.
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) name: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) success: bool,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) error: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) request_id: Option<Id>,
}

/// One step of `turn/plan/updated`.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct PlanStep {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) step: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) status: Option<String>,
}

/// `turn/plan/updated`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PlanNotification {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) plan: List<PlanStep>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) turn_id: Option<String>,
}

/// `item/fileChange/patchUpdated`; a change list that does not read as a whole is no list.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct PatchNotification {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) changes: Vec<super::FileChange>,
}

/// The fields of the notifications that carry a name or a message: `thread/name/updated`, `turn/diff/updated`,
/// `model/rerouted`, `account/updated`, `warning`, `configWarning` and `deprecationNotice`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Named {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) thread_name: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) diff: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) from_model: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) to_model: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) auth_mode: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) plan_type: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) message: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) summary: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) details: Option<String>,
}

/// `thread/tokenUsage/updated`; the usage counts once it is there, even as `null`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TokenUsageNotification {
    #[serde(default, deserialize_with = "present")]
    pub(crate) token_usage: Option<ThreadTokenUsage>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ThreadTokenUsage {
    #[serde(default, deserialize_with = "object")]
    pub(crate) total: TokenUsageBreakdown,
    #[serde(default, deserialize_with = "object")]
    pub(crate) last: TokenUsageBreakdown,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) model_context_window: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TokenUsageBreakdown {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) total_tokens: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) input_tokens: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) cached_input_tokens: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) output_tokens: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) cache_write_input_tokens: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) reasoning_output_tokens: Option<u64>,
}

/// `account/rateLimits/updated` and the answer to `account/rateLimits/read`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RateLimitsNotification {
    #[serde(default, deserialize_with = "object")]
    pub(crate) rate_limits: RateLimitSnapshot,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RateLimitSnapshot {
    /// Any value but `null` says a limit was reached.
    #[serde(default, deserialize_with = "non_null")]
    pub(crate) rate_limit_reached_type: Option<IgnoredAny>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) primary: Option<RateLimitWindow>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) secondary: Option<RateLimitWindow>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RateLimitWindow {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) used_percent: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) window_duration_mins: Option<u64>,
    /// Seconds since 1970.
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) resets_at: Option<u64>,
}

/// `thread/started`.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ThreadStarted {
    #[serde(default, deserialize_with = "object")]
    pub(crate) thread: StartedThread,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StartedThread {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) forked_from_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) ephemeral: bool,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) parent_thread_id: Option<String>,
    #[serde(default, deserialize_with = "object")]
    pub(crate) source: ThreadSource,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) agent_role: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) agent_nickname: Option<String>,
}

/// Where a thread came from; of the variants only a subagent's names its parent.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ThreadSource {
    #[serde(default, deserialize_with = "object")]
    pub(crate) sub_agent: SubAgentSource,
}

/// The one variant of `SubAgentSource` that is written in snake case.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct SubAgentSource {
    #[serde(default, deserialize_with = "object")]
    pub(crate) thread_spawn: ThreadSpawn,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ThreadSpawn {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) parent_thread_id: Option<String>,
}

impl StartedThread {
    /// The thread that spawned this one, named directly or in its source.
    pub(crate) fn parent(&self) -> Option<&str> {
        self.parent_thread_id
            .as_deref()
            .or(self.source.sub_agent.thread_spawn.parent_thread_id.as_deref())
    }
}

/// `thread/status/changed`.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct StatusNotification {
    #[serde(default, deserialize_with = "object")]
    pub(crate) status: ThreadStatus,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ThreadStatus {
    #[serde(default, rename = "type", deserialize_with = "lenient")]
    pub(crate) kind: Option<String>,
}

impl ThreadStatus {
    /// Whether a turn runs in the thread, perhaps one of another client of the server.
    pub(crate) fn is_active(&self) -> bool {
        self.kind.as_deref() == Some("active")
    }
}

/// A PTY process `thread/backgroundTerminals/list` names.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BackgroundTerminal {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) process_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) item_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) command: Option<String>,
}

/// `rawResponseItem/completed`, the model's own items, which code mode reads its script calls from.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RawItemNotification {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) turn_id: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub(crate) item: Option<RawItem>,
}

/// A Responses API item; the wire names are snake case.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct RawItem {
    #[serde(default, rename = "type", deserialize_with = "lenient")]
    pub(crate) kind: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) call_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) input: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) output: RawOutput,
}

/// The output of a custom tool call: text parts or one string.
#[derive(Debug, Default, Deserialize)]
#[serde(untagged)]
pub(crate) enum RawOutput {
    Parts(List<ContentPart>),
    Text(String),
    #[default]
    #[serde(skip)]
    None,
}

/// A part of some content: a text, or a picture as bytes in base64 or as a data URI.
#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
#[serde(from = "Value")]
pub(crate) struct ContentPart {
    pub(crate) kind: Option<String>,
    pub(crate) text: Option<String>,
    pub(crate) data: Option<String>,
    pub(crate) image_url: Option<String>,
}

impl From<Value> for ContentPart {
    fn from(value: Value) -> ContentPart {
        let head: ItemHead = ide_agent_core::json::read(&value);
        let field = |name: &str| value.get(name).and_then(Value::as_str).map(str::to_owned);
        ContentPart {
            kind: head.kind,
            text: head.text,
            data: field("data"),
            image_url: field("imageUrl"),
        }
    }
}

/// The parts of an MCP tool result, whatever else it holds.
#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
pub(crate) struct McpResult {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) content: Option<List<ContentPart>>,
}

#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
pub(crate) struct McpError {
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) message: Option<String>,
}

#[cfg(test)]
mod tests {
    use ide_agent_core::json::read;
    use serde_json::json;

    use super::*;

    #[test]
    fn a_turn_reads_whole_and_partial() {
        let whole: TurnNotification = read(&json!({"threadId": "t", "turn": {"id": "u", "status": "failed",
            "durationMs": 12, "error": {"message": "m", "additionalDetails": "d",
            "codexErrorInfo": {"httpConnectionFailed": {"httpStatusCode": 502}}}, "items": []}}));
        let error = whole.turn.error.unwrap();
        assert_eq!(whole.turn.duration_ms, Some(12));
        assert_eq!(error.codex_error_info.0.as_deref(), Some("httpConnectionFailed"));
        assert_eq!(error.additional_details.as_deref(), Some("d"));
        let partial: TurnNotification = read(&json!({"turn": {"id": 7, "error": "boom"}}));
        assert_eq!(partial.turn.id, None);
        assert_eq!(partial.turn.error.unwrap().message, None);
        let none: TurnNotification = read(&json!({"turn": {"error": null}}));
        assert!(none.turn.error.is_none());
    }

    #[test]
    fn stored_items_keep_their_times_and_unknown_ones_read_as_none() {
        let thread: ThreadHistory = read(&json!({"name": "n", "turns": [{"id": "u", "items": [
            {"type": "agentMessage", "id": "m", "text": "hi", "startedAtMs": 5},
            {"type": "agentMessage", "completedAtMs": 6}]}, "junk"]}));
        assert_eq!(thread.turns.len(), 2);
        let items = &thread.turns[0].items;
        assert!(matches!(&items[0].item, Some(Item::AgentMessage { text, .. }) if text == "hi"));
        assert_eq!(items[0].started_at_ms, Some(5));
        assert_eq!((items[1].item.as_ref(), items[1].completed_at_ms), (None, Some(6)));
        assert_eq!(thread.turns[1].id, None);
    }

    #[test]
    fn usage_counts_once_it_is_there_and_windows_only_as_objects() {
        let null: TokenUsageNotification = read(&json!({"tokenUsage": null}));
        assert_eq!(null.token_usage.unwrap().total.total_tokens, None);
        let missing: TokenUsageNotification = read(&json!({}));
        assert!(missing.token_usage.is_none());
        let limits: RateLimitsNotification = read(&json!({"rateLimits": {"primary": {"usedPercent": 85.5},
            "secondary": 3, "rateLimitReachedType": 1}}));
        let snapshot = limits.rate_limits;
        assert_eq!(snapshot.primary.unwrap().used_percent, None);
        assert!(snapshot.secondary.is_none());
        assert!(snapshot.rate_limit_reached_type.is_some());
    }

    #[test]
    fn a_subagent_names_its_parent_directly_or_in_its_source() {
        let started: ThreadStarted = read(&json!({"thread": {"id": "c", "source": {"subAgent": {"thread_spawn":
            {"parent_thread_id": "p", "depth": 1}}}, "ephemeral": "yes"}}));
        assert_eq!(started.thread.parent(), Some("p"));
        assert!(!started.thread.ephemeral);
        let source: ThreadStarted = read(&json!({"thread": {"id": "c", "source": "cli"}}));
        assert_eq!(source.thread.parent(), None);
    }

    #[test]
    fn script_output_reads_as_parts_or_text() {
        let parts: RawItemNotification = read(&json!({"turnId": "u", "item": {"type": "custom_tool_call_output",
            "call_id": "c", "output": [{"type": "input_text", "text": "a"}, 3]}}));
        let RawOutput::Parts(list) = parts.item.unwrap().output else {
            panic!()
        };
        assert_eq!(list[0].text.as_deref(), Some("a"));
        assert_eq!(list[1], ContentPart::default());
        let text: RawItemNotification = read(&json!({"item": {"output": "plain"}}));
        assert!(matches!(text.item.unwrap().output, RawOutput::Text(t) if t == "plain"));
        let null: RawItemNotification = read(&json!({"item": null}));
        assert!(matches!(null.item, Some(RawItem { kind: None, .. })));
    }

    #[test]
    fn a_completion_reads_whole_or_in_part() {
        let login: Completed = read(&json!({"loginId": "l", "success": true, "error": "e", "name": "s"}));
        assert_eq!((login.login_id.as_deref(), login.success), (Some("l"), true));
        assert_eq!((login.error.as_deref(), login.name.as_deref()), (Some("e"), Some("s")));
        let odd: Completed = read(&json!({"loginId": 1, "success": "true", "error": null}));
        assert!(odd.login_id.is_none() && !odd.success && odd.error.is_none());
        assert_eq!(
            read::<Completed>(&json!({"requestId": 4})).request_id,
            Some(Id::Number(4))
        );
        assert_eq!(
            read::<Completed>(&json!({"requestId": "r"})).request_id,
            Some(Id::Text("r".into()))
        );
        assert_eq!(read::<Completed>(&json!({"requestId": [4]})).request_id, None);
    }
}
