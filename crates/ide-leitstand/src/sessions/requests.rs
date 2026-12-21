//! What a request waiting in a session's thread asks the user.

use ide_factory::Asked;
use ide_thread::{EntryKind, Thread};

/// The questions of the request `request` that waits in `thread`.
pub(super) fn questions(thread: &Thread, request: &str) -> Vec<String> {
    thread
        .pending_requests()
        .into_iter()
        .find_map(|entry| match &entry.kind {
            EntryKind::Question(q) if q.request_id.as_deref() == Some(request) => {
                Some(q.items.iter().map(|item| item.question.clone()).collect())
            }
            _ => None,
        })
        .unwrap_or_default()
}

/// What the request `request` waiting in `thread` asks: its questions, or the tool and what it would run on (E221).
pub(super) fn asked(thread: &Thread, request: &str) -> Asked {
    thread
        .pending_requests()
        .into_iter()
        .find_map(|entry| match &entry.kind {
            EntryKind::Question(q) if q.request_id.as_deref() == Some(request) => Some(Asked {
                text: q
                    .items
                    .iter()
                    .map(|item| item.question.as_str())
                    .collect::<Vec<_>>()
                    .join("\n\n"),
                tool: None,
            }),
            EntryKind::PermissionRequest(p) if p.request_id == request => Some(Asked {
                text: permission_subject(&p.input),
                tool: Some(p.title.clone().unwrap_or_else(|| p.tool_name.clone())),
            }),
            _ => None,
        })
        .unwrap_or_default()
}

/// The part of a tool's input a person reads first: the command, the path or the address, else the input as JSON.
pub(super) fn permission_subject(input: &serde_json::Value) -> String {
    ["command", "file_path", "path", "url", "query", "pattern"]
        .iter()
        .find_map(|field| input.get(field).and_then(serde_json::Value::as_str))
        .map_or_else(
            || serde_json::to_string_pretty(input).unwrap_or_default(),
            str::to_string,
        )
}
