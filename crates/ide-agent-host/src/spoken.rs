//! What of an agent's request the iPhone's voice may allow (docs/phase-43.md, E633): reading, and never a file that
//! holds credentials.

use ide_companion::is_secret_file;
use ide_thread::{EntryKind, Thread, ToolKind};

/// The fields of a tool's input that name what it reads.
const PATHS: &[&str] = &["file_path", "path", "abs_path", "notebook_path"];

/// Whether the permission that `kind` of `thread` asks for only lets the agent read or search the project's files.
pub fn only_reads(thread: &Thread, kind: &EntryKind) -> bool {
    let EntryKind::PermissionRequest(asked) = kind else {
        return false;
    };
    if asked.is_of_app() || asked.default_to_no {
        return false;
    }
    let call = asked.tool_call.as_deref().and_then(|call| thread.entry_by_key(call));
    let Some(EntryKind::ToolCall(call)) = call.map(|entry| &entry.kind) else {
        return false;
    };
    let named = PATHS.iter().filter_map(|field| asked.input.get(field)?.as_str());
    matches!(call.kind, ToolKind::Read | ToolKind::Search)
        && !named.chain(asked.blocked_path.as_deref()).any(is_secret_file)
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use ide_thread::{Lane, PermissionRequest, RequestState, ThreadId, ToolCall, Update};
    use serde_json::json;

    use super::*;

    fn asked(request: &str, path: &str) -> EntryKind {
        EntryKind::PermissionRequest(PermissionRequest {
            request_id: request.into(),
            tool_call: Some("c".into()),
            tool_name: "Read".into(),
            title: None,
            description: None,
            reason: None,
            blocked_path: None,
            input: json!({ "file_path": path }),
            options: Vec::new(),
            default_to_no: false,
            state: RequestState::Pending,
            answered_by: None,
        })
    }

    /// Whether `asked` reads where its call is one of `kind`.
    fn reads(kind: ToolKind, asked: &EntryKind) -> bool {
        let mut thread = Thread::new(ThreadId::from("t"), "claude", "/w");
        thread.apply(Update::Put {
            lane: Lane::Main,
            key: Some("c".into()),
            at: SystemTime::UNIX_EPOCH,
            entry: EntryKind::ToolCall(ToolCall::new("c", "Read", kind)),
        });
        only_reads(&thread, asked)
    }

    #[test]
    fn only_a_call_that_reads_files_without_credentials_counts() {
        let plain = asked("r", "/w/src/main.rs");
        assert!(reads(ToolKind::Read, &plain) && reads(ToolKind::Search, &plain));
        for kind in [
            ToolKind::Execute,
            ToolKind::Edit,
            ToolKind::Fetch,
            ToolKind::Mcp,
            ToolKind::Other,
        ] {
            assert!(!reads(kind, &plain));
        }
        assert!(!reads(ToolKind::Read, &asked("r", "/Users/me/.ssh/id_ed25519")));
        let of_app = asked(&format!("{}1", ide_thread::APP_REQUEST), "/w/a");
        assert!(!reads(ToolKind::Read, &of_app), "the app asks for pushes and the like");
        let unknown = Thread::new(ThreadId::from("t"), "claude", "/w");
        assert!(!only_reads(&unknown, &plain), "a call nobody knows");
    }
}
