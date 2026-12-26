//! What the thread shows of the agent's permission requests and which of its options the user gets: a request nobody
//! could read in full, or one about a command that destroys work, never offers to allow something from now on.

use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use ide_agent_core::mapping::put;
use ide_agent_core::unreadable::{self, Unreadable};
use ide_thread::{EntryKind, PermissionOption, PermissionRequest, RequestState, RuleScope, Status, Update};
use serde_json::Value;

use super::{Mapper, Tool};

/// The thread model's options for the agent's: allowing once or always, refusing once or from now on; the agent's
/// own names are kept in the order given, by which the user's answer names one. A kind this build does not know counts as
/// refusing from now on, so that declining never picks it.
fn permission_options(options: &[acp::PermissionOption]) -> Vec<PermissionOption> {
    options
        .iter()
        .enumerate()
        .map(|(n, o)| match o.kind {
            acp::PermissionOptionKind::AllowOnce => PermissionOption::AllowOnce,
            acp::PermissionOptionKind::AllowAlways => PermissionOption::AllowAlways {
                suggestion: n,
                rule: o.name.clone(),
                scope: RuleScope::Other(String::new()),
            },
            acp::PermissionOptionKind::RejectOnce => PermissionOption::Deny,
            _ => PermissionOption::DenyAlways,
        })
        .collect()
}

/// Whether a tool call titled `title` with `input` needs a question every time: it runs a git command that destroys
/// work or a command that could not be understood. Agents name the command in the input or, without one, in the title,
/// which may also be prose and so counts only for what is found in it.
fn always_asks(title: &str, input: &Value) -> bool {
    ide_thread::shell::always_asks_input(input).is_some()
        || (ide_thread::shell::command_of(input).is_none() && ide_thread::shell::destructive_git(title).is_some())
}

/// What of the request about a tool call titled `title` with `input` is unreadable: a command the input names but not
/// as text, or everything where neither input nor title say what is to be allowed. Some agents name the command only
/// in the title.
fn unreadable(title: &str, kind: acp::ToolKind, input: &Value) -> Option<Unreadable> {
    if input.get("command").is_some() {
        return unreadable::command(input).err();
    }
    let untitled = title.trim().is_empty();
    untitled.then_some(match kind {
        acp::ToolKind::Execute => Unreadable::Command,
        _ => Unreadable::Request,
    })
}

impl Mapper {
    /// The agent asks to run a tool call; `request` is the app's id for the question. Gives the key of its entry and
    /// those of the agent's options the user may pick.
    pub(crate) fn permission(
        &mut self,
        request: &str,
        asked: &acp::RequestPermissionRequest,
        at: SystemTime,
    ) -> (String, Vec<acp::PermissionOption>, Vec<Update>) {
        let call = &asked.tool_call;
        let mut out = self.tool_update(call, at);
        let id = call.tool_call_id.0.to_string();
        let Tool {
            name,
            title,
            kind,
            mut input,
            ..
        } = self.tools.get(&id).cloned().unwrap_or_default();
        if let Some(given) = &call.fields.raw_input {
            input.clone_from(given);
        }
        let unreadable = unreadable(&title, kind, &input);
        let once = unreadable.is_some() || always_asks(&title, &input);
        let mut options = asked.options.clone();
        options.retain(|option| !once || option.kind != acp::PermissionOptionKind::AllowAlways);
        let entry = PermissionRequest {
            request_id: request.to_string(),
            tool_call: Some(id),
            tool_name: name,
            title: Some(title).filter(|t| !t.is_empty()),
            description: None,
            reason: unreadable.map(|what| what.reason(None)),
            blocked_path: (call.fields.locations.as_ref())
                .and_then(|l| l.first())
                .map(|l| l.path.to_string_lossy().into_owned()),
            input,
            options: permission_options(&options),
            default_to_no: once,
            state: RequestState::Pending,
            answered_by: None,
        };
        let key = format!("permission-{request}");
        out.push(put(key.clone(), at, EntryKind::PermissionRequest(entry)));
        out.push(Update::Status(Status::RequiresAction));
        (key, options, out)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The entry and the options offered for a request about `call` with every kind of option.
    fn asked(call: Value) -> (PermissionRequest, Vec<acp::PermissionOptionKind>) {
        let request: acp::RequestPermissionRequest = serde_json::from_value(json!({
            "sessionId": "s-1", "toolCall": call, "options": [
                {"optionId": "always", "name": "Always", "kind": "allow_always"},
                {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
                {"optionId": "reject", "name": "Reject", "kind": "reject_once"}
            ]
        }))
        .unwrap();
        let (_, options, updates) = Mapper::new().permission("p1", &request, SystemTime::UNIX_EPOCH);
        let entry = updates.into_iter().find_map(|update| match update {
            Update::Put {
                entry: EntryKind::PermissionRequest(entry),
                ..
            } => Some(entry),
            _ => None,
        });
        let entry = entry.expect("a permission request");
        assert_eq!(
            entry.options.len(),
            options.len(),
            "an answer names an option by its place"
        );
        (entry, options.iter().map(|option| option.kind).collect())
    }

    const ONCE: [acp::PermissionOptionKind; 2] = [
        acp::PermissionOptionKind::AllowOnce,
        acp::PermissionOptionKind::RejectOnce,
    ];

    #[test]
    fn a_destructive_git_command_is_found_in_the_input_or_else_the_title() {
        assert!(always_asks("Run command", &json!({"command": "git push --force"})));
        assert!(always_asks(
            "Run command",
            &json!({"command": ["git", "clean", "-fdx"]})
        ));
        assert!(always_asks("`git -C x reset --hard`", &Value::Null));
        assert!(!always_asks("git reset --hard", &json!({"command": "git status"})));
        assert!(!always_asks("Read notes.md", &json!({"path": "notes.md"})));
        assert!(always_asks("Run command", &json!({"command": "cargo test 'x"})));
        assert!(
            !always_asks("Read the user's notes", &Value::Null),
            "a title may be prose"
        );
    }

    #[test]
    fn a_request_about_a_destructive_git_command_offers_no_lasting_permission() {
        let (entry, options) = asked(json!({
            "toolCallId": "c1", "title": "git reset --hard", "kind": "execute", "status": "pending",
            "rawInput": {"command": "git reset --hard HEAD~1"}
        }));
        assert!(entry.default_to_no && entry.reason.is_none());
        assert_eq!(options, ONCE);
    }

    #[test]
    fn a_request_that_cannot_be_read_offers_nothing_lasting_and_says_so() {
        for (call, what) in [
            (json!({"title": "Run", "rawInput": {"command": 7}}), Unreadable::Command),
            (
                json!({"title": "Run", "rawInput": {"command": ["rm", 7]}}),
                Unreadable::Command,
            ),
            (
                json!({"title": "Run", "rawInput": {"command": ""}}),
                Unreadable::Command,
            ),
            (json!({"title": "", "kind": "execute"}), Unreadable::Command),
            (json!({"title": " ", "rawInput": {"path": "a"}}), Unreadable::Request),
            (json!({}), Unreadable::Request),
        ] {
            let mut call = call;
            call["toolCallId"] = json!("c1");
            let (entry, options) = asked(call.clone());
            assert_eq!(options, ONCE, "{call}");
            assert!(entry.default_to_no);
            assert_eq!(entry.reason, Some(what.words()), "{call}");
        }
        for call in [
            json!({"toolCallId": "c1", "title": "ls -la", "kind": "execute"}),
            json!({"toolCallId": "c1", "title": "Run", "rawInput": {"command": "ls"}}),
        ] {
            let (entry, options) = asked(call);
            assert_eq!((options.len(), entry.default_to_no, entry.reason), (3, false, None));
        }
    }

    #[test]
    fn refusing_once_and_from_now_on_are_told_apart() {
        let options: Vec<acp::PermissionOption> = serde_json::from_value(json!([
            {"optionId": "a", "name": "a", "kind": "reject_once"},
            {"optionId": "b", "name": "b", "kind": "reject_always"},
            {"optionId": "c", "name": "c", "kind": "allow_once"}
        ]))
        .unwrap();
        assert_eq!(
            permission_options(&options),
            [
                PermissionOption::Deny,
                PermissionOption::DenyAlways,
                PermissionOption::AllowOnce
            ]
        );
    }
}
