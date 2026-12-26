//! How the agent's session updates change the thread (E4); `docs/acp.md` has the table this follows. Streamed text
//! goes into one entry until something else arrives; tool calls are keyed by the agent's id for them; what the
//! thread model has no place for is ignored, never guessed at.
#![deny(clippy::indexing_slicing)]

mod ending;
mod permission;
mod pictures;

use std::collections::HashMap;
use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use ide_agent_core::Turn;
use ide_agent_core::mapping::{Keys, Stream, begun, finish_all, new_origin, put};
use ide_thread::{
    EntryKind, ErrorKind, Notice, Status, TextEdit, Todo, TodoStatus, ToolCall, ToolKind, ToolOutput, ToolPatch,
    ToolStatus, ToolView, Update, UserMessage,
};
use serde_json::Value;

use crate::capabilities::{Capabilities, Category, Learn};
use crate::diff;

/// Turns what the agent reports into changes of the thread.
#[derive(Debug, Default)]
pub struct Mapper {
    keys: Keys,
    /// The entry streaming text now: its key, what it is and the agent's id for the message.
    open: Option<(String, Stream, Option<String>)>,
    /// A user message the agent replays while loading a session: its key and its text so far.
    user: Option<(String, String)>,
    /// Where the user's prompt stands. The agent names no turn, so it goes by the key of its user message.
    pub(crate) turn: Turn<String>,
    /// The entry of the running turn's plan.
    plan: Option<String>,
    /// The tool calls so far by the agent's id.
    tools: HashMap<String, Tool>,
}

/// What a tool call said of itself, which an update or a permission request may leave out.
#[derive(Debug, Clone, Default)]
struct Tool {
    name: String,
    title: String,
    kind: acp::ToolKind,
    /// Dropped once the call ended.
    input: Value,
    /// Whether the running turn waits for its end.
    open: bool,
}

/// What a content block reads as in markdown; images and audio have no text.
fn block_text(block: &acp::ContentBlock) -> Option<String> {
    match block {
        acp::ContentBlock::Text(text) => Some(text.text.clone()),
        acp::ContentBlock::ResourceLink(link) => Some(format!(
            "[{}]({})",
            link.title.as_deref().unwrap_or(&link.name),
            link.uri
        )),
        acp::ContentBlock::Resource(resource) => match &resource.resource {
            acp::EmbeddedResourceResource::TextResourceContents(text) => Some(format!("[{0}]({0})", text.uri)),
            _ => None,
        },
        _ => None,
    }
}

fn tool_kind(kind: &acp::ToolKind) -> ToolKind {
    match kind {
        acp::ToolKind::Read => ToolKind::Read,
        acp::ToolKind::Edit => ToolKind::Edit,
        acp::ToolKind::Delete => ToolKind::Delete,
        acp::ToolKind::Move => ToolKind::Move,
        acp::ToolKind::Search => ToolKind::Search,
        acp::ToolKind::Execute => ToolKind::Execute,
        acp::ToolKind::Think => ToolKind::Think,
        acp::ToolKind::Fetch => ToolKind::Fetch,
        acp::ToolKind::SwitchMode => ToolKind::SwitchMode,
        _ => ToolKind::Other,
    }
}

fn tool_status(status: &acp::ToolCallStatus) -> ToolStatus {
    match status {
        acp::ToolCallStatus::InProgress => ToolStatus::InProgress,
        acp::ToolCallStatus::Completed => ToolStatus::Completed,
        acp::ToolCallStatus::Failed => ToolStatus::Failed,
        _ => ToolStatus::Pending,
    }
}

fn field<'a>(input: &'a Value, names: &[&str]) -> Option<&'a str> {
    names.iter().find_map(|n| input.get(*n).and_then(Value::as_str))
}

/// The input field by field, as far as the kind and the input say it.
fn view(
    kind: &ToolKind,
    input: &Value,
    content: &[acp::ToolCallContent],
    locations: &[acp::ToolCallLocation],
) -> ToolView {
    let diff = content.iter().find_map(|c| match c {
        acp::ToolCallContent::Diff(d) => Some(d),
        _ => None,
    });
    if let Some(diff) = diff {
        let path = diff.path.to_string_lossy().into_owned();
        return match &diff.old_text {
            Some(old) => ToolView::Edit {
                path,
                edits: vec![TextEdit {
                    old: old.clone(),
                    new: diff.new_text.clone(),
                    replace_all: false,
                }],
            },
            None => ToolView::Write {
                path,
                content: diff.new_text.clone(),
            },
        };
    }
    let location = locations.first();
    match kind {
        ToolKind::Execute => {
            ide_thread::shell::command_of(input).map_or(ToolView::Other, |command| ToolView::Command {
                command,
                description: field(input, &["description"]).map(str::to_string),
                background: false,
                timeout: None,
            })
        }
        ToolKind::Read => field(input, &["path", "file_path", "abs_path"])
            .map(str::to_string)
            .or_else(|| location.map(|l| l.path.to_string_lossy().into_owned()))
            .map_or(ToolView::Other, |path| ToolView::Read {
                path,
                offset: location.and_then(|l| l.line).map(u64::from),
                limit: None,
            }),
        ToolKind::Search => field(input, &["pattern", "query"]).map_or(ToolView::Other, |pattern| ToolView::Search {
            pattern: pattern.to_string(),
            path: field(input, &["path"]).map(str::to_string),
            glob: field(input, &["glob", "include"]).map(str::to_string),
            results: None,
        }),
        ToolKind::Fetch => field(input, &["url"]).map_or(ToolView::Other, |url| ToolView::Fetch {
            url: url.to_string(),
            prompt: field(input, &["prompt"]).map(str::to_string),
        }),
        _ => ToolView::Other,
    }
}

/// What the call returned: its diff, else its text, else its raw output.
fn output(content: &[acp::ToolCallContent], raw: Option<&Value>) -> Option<ToolOutput> {
    for item in content {
        if let acp::ToolCallContent::Diff(d) = item {
            return Some(ToolOutput::Diff {
                path: d.path.to_string_lossy().into_owned(),
                hunks: diff::hunks(d.old_text.as_deref().unwrap_or_default(), &d.new_text),
            });
        }
    }
    let text: Vec<String> = content
        .iter()
        .filter_map(|c| match c {
            acp::ToolCallContent::Content(c) => block_text(&c.content),
            _ => None,
        })
        .collect();
    if !text.is_empty() {
        return Some(ToolOutput::Text(text.join("\n")));
    }
    match raw? {
        Value::String(s) => Some(ToolOutput::Text(s.clone())),
        Value::Object(map) if map.contains_key("stdout") || map.contains_key("stderr") => Some(ToolOutput::Terminal {
            stdout: map.get("stdout").and_then(Value::as_str).unwrap_or_default().into(),
            stderr: map
                .get("stderr")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            interrupted: false,
        }),
        _ => None,
    }
}

fn todos(plan: &acp::Plan) -> Vec<Todo> {
    plan.entries
        .iter()
        .map(|e| Todo {
            content: e.content.clone(),
            active_form: None,
            status: match e.status {
                acp::PlanEntryStatus::InProgress => TodoStatus::InProgress,
                acp::PlanEntryStatus::Completed => TodoStatus::Completed,
                _ => TodoStatus::Pending,
            },
        })
        .collect()
}

impl Mapper {
    /// A mapper for a thread, new or one an earlier session filled.
    pub fn new() -> Mapper {
        Mapper {
            keys: Keys::new(new_origin()),
            ..Mapper::default()
        }
    }

    /// The app's id for the session's `n`th permission request.
    pub(crate) fn request_id(&self, n: u64) -> String {
        self.keys.request(n)
    }

    /// Ends the text that streams now.
    pub(crate) fn settle(&mut self, at: SystemTime) -> Vec<Update> {
        self.user = None;
        finish_all(self.open.take().map(|(key, ..)| key), at)
    }

    /// A prompt the user sent, which starts a turn, and the key of its entry; `None` while another turn is on its way.
    pub(crate) fn begin_turn(&mut self, message: &UserMessage, at: SystemTime) -> Option<(String, Vec<Update>)> {
        let key = self.keys.next("user");
        if !self.turn.start(&key) {
            return None;
        }
        self.plan = None;
        let mut out = self.settle(at);
        out.extend(begun(&key, message, at));
        Some((key, out))
    }

    /// The prompt `key` is out, so the agent can be told to stop; whether the user asked for that before.
    pub(crate) fn prompt_sent(&mut self, key: &str) -> bool {
        let awaited = self.turn.awaited();
        let waits = awaited.key.as_deref() == Some(key);
        if waits {
            self.turn.started(key.to_owned());
        }
        waits && awaited.stop
    }

    /// The agent answered the prompt `key`; whether that ends the turn, as one is over already where the session
    /// ended.
    pub(crate) fn prompt_answered(&mut self, key: &str) -> bool {
        if self.turn.id().is_some_and(|turn| turn == key) {
            return self.turn.ended().is_some();
        }
        self.turn.refused(key)
    }

    /// The turn ended for `reason`, the agent's stop reason as it named it on the wire.
    pub(crate) fn end_turn(&mut self, reason: acp::StopReason, at: SystemTime) -> Vec<Update> {
        self.turn = Turn::Idle;
        let mut out = self.settle(at);
        let open = self.close_calls(at);
        out.extend(open.into_iter().filter(|_| reason != acp::StopReason::EndTurn));
        out.push(Update::Status(Status::Idle));
        let notice = match reason {
            acp::StopReason::EndTurn => None,
            acp::StopReason::Cancelled => Some(Notice::Interrupted),
            other => Some(Notice::Error {
                kind: ErrorKind::Turn,
                message: wire_name(other),
            }),
        };
        out.extend(notice.map(|notice| self.keys.notice(notice, at)));
        out
    }

    /// A failure that ends the turn, such as a prompt the agent rejected.
    pub(crate) fn turn_failed(&mut self, kind: ErrorKind, message: String, at: SystemTime) -> Vec<Update> {
        self.turn = Turn::Idle;
        let mut out = self.error(kind, message, at);
        out.extend(self.close_calls(at));
        out.push(Update::Status(Status::Idle));
        out
    }

    /// A failure to show in the thread; a turn goes on.
    pub(crate) fn error(&mut self, kind: ErrorKind, message: String, at: SystemTime) -> Vec<Update> {
        let mut out = self.settle(at);
        out.push(self.keys.error(kind, message, at));
        out
    }

    fn stream(&mut self, kind: Stream, chunk: &acp::ContentChunk, at: SystemTime) -> Vec<Update> {
        let Some(text) = block_text(&chunk.content) else {
            return Vec::new();
        };
        let id = chunk.message_id.as_ref().map(|m| m.0.to_string());
        let same = matches!(&self.open, Some((_, k, open_id)) if *k == kind && (id.is_none() || *open_id == id));
        let mut out = Vec::new();
        if !same {
            out = self.settle(at);
            let key = self.keys.next(match kind {
                Stream::Message => "message",
                Stream::Thought => "thought",
            });
            out.push(put(key.clone(), at, kind.entry()));
            self.open = Some((key, kind, id));
        }
        if let Some((key, ..)) = &self.open {
            out.push(Update::Append { key: key.clone(), text });
        }
        out
    }

    /// A user message of a loaded session; that of a turn under way only echoes the prompt the thread shows already.
    fn replayed_user(&mut self, chunk: &acp::ContentChunk, at: SystemTime) -> Vec<Update> {
        let Some(text) = block_text(&chunk.content).filter(|_| self.turn.is_idle()) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if self.user.is_none() {
            out = self.settle(at);
            let key = self.keys.next("user");
            self.user = Some((key, String::new()));
        }
        let Some((key, so_far)) = self.user.as_mut() else {
            return out;
        };
        so_far.push_str(&text);
        let message = UserMessage {
            text: so_far.clone(),
            ..UserMessage::default()
        };
        out.push(put(key.clone(), at, EntryKind::UserMessage(message)));
        out
    }

    fn tool_call(&mut self, call: &acp::ToolCall, at: SystemTime) -> Vec<Update> {
        let mut out = self.settle(at);
        let id = call.tool_call_id.0.to_string();
        let kind = tool_kind(&call.kind);
        let input = call.raw_input.clone().unwrap_or(Value::Null);
        let status = tool_status(&call.status);
        let name = call.name.clone().unwrap_or_else(|| call.title.clone());
        let ended = matches!(status, ToolStatus::Completed | ToolStatus::Failed);
        let known = Tool {
            name: name.clone(),
            title: call.title.clone(),
            kind: call.kind,
            input: if ended { Value::Null } else { input.clone() },
            open: !ended,
        };
        self.tools.insert(id.clone(), known);
        let view = view(&kind, &input, &call.content, &call.locations);
        let mut entry = ToolCall::new(id.clone(), name, kind);
        entry.title = call.title.clone();
        if status != ToolStatus::Pending {
            entry.started = Some(at);
        }
        entry.status = status;
        entry.view = view;
        entry.output = output(&call.content, call.raw_output.as_ref());
        entry.set_pictures(pictures::of(&call.content));
        entry.input = input;
        if ended {
            entry.ended = Some(at);
        }
        out.push(put(id, at, EntryKind::ToolCall(entry)));
        out
    }

    fn tool_update(&mut self, update: &acp::ToolCallUpdate, at: SystemTime) -> Vec<Update> {
        let id = update.tool_call_id.0.to_string();
        let fields = &update.fields;
        let Some(known) = self.tools.get_mut(&id) else {
            let mut call = acp::ToolCall::new(update.tool_call_id.clone(), fields.title.clone().unwrap_or_default());
            call.kind = fields.kind.unwrap_or_default();
            call.status = fields.status.unwrap_or_default();
            call.name.clone_from(&fields.name);
            call.content = fields.content.clone().unwrap_or_default();
            call.locations = fields.locations.clone().unwrap_or_default();
            call.raw_input.clone_from(&fields.raw_input);
            call.raw_output.clone_from(&fields.raw_output);
            return self.tool_call(&call, at);
        };
        if let Some(name) = &fields.name {
            known.name.clone_from(name);
        }
        if let Some(title) = &fields.title {
            known.title.clone_from(title);
        }
        if let Some(kind) = fields.kind {
            known.kind = kind;
        }
        if let Some(input) = &fields.raw_input {
            known.input.clone_from(input);
        }
        let content = fields.content.as_deref().unwrap_or_default();
        let locations = fields.locations.as_deref().unwrap_or_default();
        let shows_more = fields.raw_input.is_some()
            || fields.kind.is_some()
            || !locations.is_empty()
            || (content.iter()).any(|item| matches!(item, acp::ToolCallContent::Diff(_)));
        let view = shows_more.then(|| view(&tool_kind(&known.kind), &known.input, content, locations));
        let status = fields.status.as_ref().map(tool_status);
        if matches!(status, Some(ToolStatus::Completed | ToolStatus::Failed)) {
            known.input = Value::Null;
            known.open = false;
        }
        let mut out = self.settle(at);
        let patch = ToolPatch {
            input: fields.raw_input.clone(),
            kind: fields.kind.as_ref().map(tool_kind),
            title: fields.title.clone(),
            view: view.filter(|v| *v != ToolView::Other),
            started: (status == Some(ToolStatus::InProgress)).then_some(at),
            ended: matches!(status, Some(ToolStatus::Completed | ToolStatus::Failed)).then_some(at),
            status,
            output: output(content, fields.raw_output.as_ref()),
            pictures: Some(pictures::of(content)).filter(|pictures| !pictures.is_empty()),
            ..ToolPatch::default()
        };
        out.push(Update::Tool { key: id, patch });
        out
    }

    /// Maps one session update; `caps` learns what the session now offers, and the flag says whether it changed.
    pub(crate) fn update(
        &mut self,
        update: &acp::SessionUpdate,
        caps: &mut Capabilities,
        at: SystemTime,
    ) -> (Vec<Update>, bool) {
        let updates = match update {
            acp::SessionUpdate::AgentMessageChunk(chunk) => self.stream(Stream::Message, chunk, at),
            acp::SessionUpdate::AgentThoughtChunk(chunk) => self.stream(Stream::Thought, chunk, at),
            acp::SessionUpdate::UserMessageChunk(chunk) => self.replayed_user(chunk, at),
            acp::SessionUpdate::ToolCall(call) => self.tool_call(call, at),
            acp::SessionUpdate::ToolCallUpdate(call) => self.tool_update(call, at),
            acp::SessionUpdate::Plan(plan) => {
                let mut out = self.settle(at);
                let key = self.plan.get_or_insert_with(|| self.keys.next("plan"));
                out.extend(ide_agent_core::mapping::todos(key.clone(), todos(plan), at));
                out
            }
            acp::SessionUpdate::SessionInfoUpdate(info) => match &info.title {
                agent_client_protocol::schema::MaybeUndefined::Value(title) => vec![Update::Title(title.clone())],
                _ => Vec::new(),
            },
            acp::SessionUpdate::UsageUpdate(usage) => vec![crate::usage::context(usage)],
            acp::SessionUpdate::AvailableCommandsUpdate(commands) => {
                caps.learn_commands(&commands.available_commands);
                return (Vec::new(), true);
            }
            acp::SessionUpdate::CurrentModeUpdate(mode) => {
                let id = mode.current_mode_id.0.to_string();
                caps.mode = Some(id.clone());
                return (vec![Update::Mode(id)], true);
            }
            acp::SessionUpdate::ConfigOptionUpdate(options) => {
                caps.learn_options(&options.config_options);
                return (self.options_changed(caps), true);
            }
            _ => Vec::new(),
        };
        (updates, false)
    }

    /// The thread's model, thought level and mode as the session's options now set them, by the agent's ids.
    pub(crate) fn options_changed(&self, caps: &Capabilities) -> Vec<Update> {
        let mut out = Vec::new();
        if let Some(model) = caps.model() {
            out.push(Update::Model(model.current_value()));
        }
        if let Some(level) = caps.thought_level() {
            out.push(Update::Effort(Some(level.current_value())));
        }
        if let Some(mode) = caps.options.iter().find(|o| o.category == Category::Mode) {
            out.push(Update::Mode(mode.current_value()));
        }
        out
    }

    /// Maps the parameters of a `session/update` notification as JSON; what the protocol does not define is ignored.
    pub fn apply_json(&mut self, params: &Value, caps: &mut Capabilities, at: SystemTime) -> (Vec<Update>, bool) {
        match serde_json::from_value::<acp::SessionNotification>(params.clone()) {
            Ok(notification) => self.update(&notification.update, caps, at),
            Err(error) => {
                ide_core::diag::report("acp: reading a session update", error);
                (Vec::new(), false)
            }
        }
    }

    /// Maps the answer to `session/prompt` as JSON, such as `{"stopReason": "max_tokens"}`, which ends the turn; an
    /// answer of another shape changes nothing.
    pub fn prompt_answered_json(&mut self, response: &Value, at: SystemTime) -> Vec<Update> {
        match serde_json::from_value::<acp::PromptResponse>(response.clone()) {
            Ok(response) => self.end_turn(response.stop_reason, at),
            Err(error) => {
                ide_core::diag::report("acp: reading the answer to a prompt", error);
                Vec::new()
            }
        }
    }
}

/// The protocol's name for `reason`, such as `max_tokens`.
fn wire_name(reason: acp::StopReason) -> String {
    match serde_json::to_value(reason) {
        Ok(Value::String(name)) => name,
        _ => format!("{reason:?}"),
    }
}

#[cfg(test)]
mod tests {
    use ide_thread::Lane;
    use serde_json::json;

    use super::*;

    fn thread_after(updates: &[Value]) -> (ide_thread::Thread, Capabilities) {
        let mut mapper = Mapper::new();
        let mut caps = Capabilities::default();
        let mut thread = ide_thread::Thread::new(ide_thread::ThreadId::new(), "acp", "/w");
        for update in updates {
            let params = json!({"sessionId": "s-1", "update": update});
            let (changes, _) = mapper.apply_json(&params, &mut caps, SystemTime::UNIX_EPOCH);
            thread.apply_all(changes);
        }
        (thread, caps)
    }

    fn call(thread: &ide_thread::Thread, id: &str) -> ToolCall {
        match &thread.entry_by_key(id).map(|e| &e.kind) {
            Some(EntryKind::ToolCall(call)) => call.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn texts(thread: &ide_thread::Thread) -> Vec<String> {
        thread
            .entries(&Lane::Main)
            .iter()
            .filter_map(|e| match &e.kind {
                EntryKind::AgentMessage(m) => Some(m.markdown.to_string()),
                EntryKind::Thought(t) => Some(format!("thought: {}", t.text)),
                EntryKind::UserMessage(m) => Some(format!("user: {}", m.text)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn links_and_resources_read_as_markdown_links_and_images_add_nothing() {
        let chunk = |kind: &str, content: Value| json!({"sessionUpdate": kind, "content": content});
        let (thread, _) = thread_after(&[
            chunk("agent_thought_chunk", json!({"type": "text", "text": "Looking."})),
            chunk("agent_message_chunk", json!({"type": "text", "text": "See "})),
            chunk(
                "agent_message_chunk",
                json!({"type": "resource_link", "name": "a.rs", "uri": "file:///w/a.rs"}),
            ),
            chunk(
                "agent_message_chunk",
                json!({"type": "resource_link", "name": "b", "title": "B file", "uri": "file:///w/b"}),
            ),
            chunk(
                "agent_message_chunk",
                json!({"type": "resource", "resource": {"uri": "file:///w/c.md", "text": "# C"}}),
            ),
            chunk(
                "agent_message_chunk",
                json!({"type": "resource", "resource": {"uri": "file:///w/d.bin", "blob": "AAEC"}}),
            ),
            chunk(
                "agent_message_chunk",
                json!({"type": "image", "data": "iVBORw==", "mimeType": "image/png"}),
            ),
            chunk(
                "user_message_chunk",
                json!({"type": "text", "text": "an earlier prompt"}),
            ),
        ]);
        assert_eq!(
            texts(&thread),
            [
                "thought: Looking.",
                "See [a.rs](file:///w/a.rs)[B file](file:///w/b)[file:///w/c.md](file:///w/c.md)",
                "user: an earlier prompt"
            ]
        );
    }

    /// A `tool_call` update for the call `id` of `kind` with `input` and the further fields `extra`.
    fn tool(id: &str, kind: &str, input: Value, extra: Value) -> Value {
        let mut call = json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": id, "kind": kind,
                              "status": "in_progress", "rawInput": input});
        call.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        call
    }

    #[test]
    fn each_kind_of_tool_call_shows_its_input_field_by_field() {
        let (thread, _) = thread_after(&[
            tool(
                "run",
                "execute",
                json!({"command": ["cargo", "test"], "description": "tests"}),
                json!({}),
            ),
            tool(
                "read",
                "read",
                json!({}),
                json!({"locations": [{"path": "/w/a.rs", "line": 40}]}),
            ),
            tool(
                "find",
                "search",
                json!({"query": "fn main", "path": "src", "include": "*.rs"}),
                json!({}),
            ),
            tool(
                "get",
                "fetch",
                json!({"url": "https://example.test", "prompt": "the title"}),
                json!({}),
            ),
            tool(
                "new",
                "edit",
                json!({}),
                json!({"content": [{"type": "diff", "path": "/w/n.rs", "newText": "fn n() {}\n"}]}),
            ),
        ]);
        assert_eq!(
            call(&thread, "run").view,
            ToolView::Command {
                command: "cargo test".into(),
                description: Some("tests".into()),
                background: false,
                timeout: None
            }
        );
        assert_eq!(
            call(&thread, "read").view,
            ToolView::Read {
                path: "/w/a.rs".into(),
                offset: Some(40),
                limit: None
            }
        );
        assert_eq!(
            call(&thread, "find").view,
            ToolView::Search {
                pattern: "fn main".into(),
                path: Some("src".into()),
                glob: Some("*.rs".into()),
                results: None
            }
        );
        assert_eq!(
            call(&thread, "get").view,
            ToolView::Fetch {
                url: "https://example.test".into(),
                prompt: Some("the title".into())
            }
        );
        let new = call(&thread, "new");
        assert_eq!(
            new.view,
            ToolView::Write {
                path: "/w/n.rs".into(),
                content: "fn n() {}\n".into()
            }
        );
        assert!(matches!(new.output, Some(ToolOutput::Diff { ref path, .. }) if path == "/w/n.rs"));
    }

    #[test]
    fn an_update_without_a_kind_keeps_the_calls_kind_and_its_input() {
        let update = |id: &str, extra: Value| {
            let mut update = json!({"sessionUpdate": "tool_call_update", "toolCallId": id});
            update
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            update
        };
        let (thread, _) = thread_after(&[
            tool("run", "execute", json!({}), json!({})),
            update("run", json!({"rawInput": {"command": "cargo test"}})),
            update(
                "run",
                json!({"status": "completed", "content": [
                {"type": "content", "content": {"type": "text", "text": "ok"}}]}),
            ),
            tool("later", "other", json!({"path": "/w/a.rs"}), json!({})),
            update("later", json!({"kind": "read"})),
        ]);
        let run = call(&thread, "run");
        assert_eq!((&run.kind, run.status), (&ToolKind::Execute, ToolStatus::Completed));
        assert!(matches!(&run.view, ToolView::Command { command, .. } if command == "cargo test"));
        let later = call(&thread, "later");
        assert_eq!(later.kind, ToolKind::Read);
        assert!(matches!(&later.view, ToolView::Read { path, .. } if path == "/w/a.rs"));
    }

    #[test]
    fn each_kind_of_tool_call_keeps_its_kind_and_its_output_in_the_shape_it_came() {
        let (thread, _) = thread_after(&[
            tool(
                "rm",
                "delete",
                json!({"path": "/w/x"}),
                json!({"status": "completed", "rawOutput": "removed"}),
            ),
            tool(
                "mv",
                "move",
                json!({}),
                json!({"status": "failed", "rawOutput": {"stdout": "", "stderr": "denied"}}),
            ),
            tool("plan", "think", json!({}), json!({"rawOutput": {"steps": 3}})),
            tool(
                "mode",
                "switch_mode",
                json!({}),
                json!({"content": [{"type": "content", "content": {"type": "text", "text": "now in plan mode"}}]}),
            ),
            tool("odd", "other", json!({}), json!({})),
        ]);
        let rm = call(&thread, "rm");
        assert_eq!((rm.kind, rm.status), (ToolKind::Delete, ToolStatus::Completed));
        assert_eq!(rm.output, Some(ToolOutput::Text("removed".into())));
        assert!(rm.ended.is_some());
        let mv = call(&thread, "mv");
        assert_eq!((mv.kind, mv.status), (ToolKind::Move, ToolStatus::Failed));
        assert_eq!(
            mv.output,
            Some(ToolOutput::Terminal {
                stdout: Default::default(),
                stderr: "denied".into(),
                interrupted: false
            })
        );
        assert_eq!(call(&thread, "plan").kind, ToolKind::Think);
        assert_eq!(
            call(&thread, "plan").output,
            None,
            "an output of no known shape is left out"
        );
        assert_eq!(call(&thread, "mode").kind, ToolKind::SwitchMode);
        assert_eq!(
            call(&thread, "mode").output,
            Some(ToolOutput::Text("now in plan mode".into()))
        );
        assert_eq!(
            (call(&thread, "odd").kind, call(&thread, "odd").view.clone()),
            (ToolKind::Other, ToolView::Other)
        );
    }

    #[test]
    fn an_update_renames_a_known_call_and_one_for_an_unknown_call_starts_it() {
        let (thread, _) = thread_after(&[
            json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "Read", "kind": "read", "status": "pending"}),
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "title": "Read a.rs", "kind": "read",
                   "status": "completed", "rawInput": {"path": "a.rs"}}),
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "c2", "title": "Fetch", "kind": "fetch",
                   "status": "in_progress", "rawInput": {"url": "https://example.test"}}),
        ]);
        let first = call(&thread, "c1");
        assert_eq!(
            (first.title.as_str(), first.status),
            ("Read a.rs", ToolStatus::Completed)
        );
        assert_eq!(
            first.view,
            ToolView::Read {
                path: "a.rs".into(),
                offset: None,
                limit: None
            }
        );
        let second = call(&thread, "c2");
        assert_eq!(
            (second.title.as_str(), second.status),
            ("Fetch", ToolStatus::InProgress)
        );
        assert!(second.started.is_some() && second.ended.is_none());
    }

    #[test]
    fn titles_modes_and_options_the_agent_announces_reach_the_thread() {
        let option = |id: &str, category: &str, current: &str| {
            json!({"id": id, "name": id, "category": category, "type": "select", "currentValue": current,
                   "options": [{"value": current, "name": current}]})
        };
        let (thread, caps) = thread_after(&[
            json!({"sessionUpdate": "session_info_update", "title": "Fix the parser"}),
            json!({"sessionUpdate": "current_mode_update", "currentModeId": "plan"}),
            json!({"sessionUpdate": "config_option_update", "configOptions": [
                option("model", "model", "deep"), option("effort", "thought_level", "high"), option("mode", "mode", "code")
            ]}),
            json!({"sessionUpdate": "plan", "entries": [
                {"content": "parse", "priority": "high", "status": "completed"},
                {"content": "test", "priority": "medium", "status": "in_progress"},
                {"content": "ship", "priority": "low", "status": "pending"}
            ]}),
            json!({"sessionUpdate": "not_in_the_protocol"}),
        ]);
        assert_eq!(thread.title(), "Fix the parser");
        assert_eq!(
            (thread.model(), thread.effort(), thread.mode()),
            (Some("deep"), Some("high"), Some("code"))
        );
        assert_eq!(caps.mode.as_deref(), Some("plan"));
        let statuses: Vec<TodoStatus> = thread.todos().iter().map(|t| t.status.clone()).collect();
        assert_eq!(
            statuses,
            [TodoStatus::Completed, TodoStatus::InProgress, TodoStatus::Pending]
        );
    }

    #[test]
    fn a_turn_that_stops_early_or_fails_says_why() {
        let mut mapper = Mapper::new();
        let mut thread = ide_thread::Thread::new(ide_thread::ThreadId::new(), "acp", "/w");
        let at = SystemTime::UNIX_EPOCH;
        for reason in [
            acp::StopReason::EndTurn,
            acp::StopReason::Cancelled,
            acp::StopReason::MaxTokens,
        ] {
            thread.apply_all(mapper.begin_turn(&UserMessage::default(), at).unwrap().1);
            thread.apply_all(mapper.end_turn(reason, at));
        }
        thread.apply_all(mapper.turn_failed(ErrorKind::Process, "the agent exited".into(), at));
        let notices: Vec<Notice> = thread
            .entries(&Lane::Main)
            .iter()
            .filter_map(|e| match &e.kind {
                EntryKind::Notice(n) => Some(n.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            notices,
            [
                Notice::Interrupted,
                Notice::Error {
                    kind: ErrorKind::Turn,
                    message: "max_tokens".into()
                },
                Notice::Error {
                    kind: ErrorKind::Process,
                    message: "the agent exited".into()
                }
            ]
        );
        assert_eq!(thread.status(), Status::Idle);
    }

    #[test]
    fn one_prompt_starts_a_turn_and_only_its_own_answer_ends_it() {
        let mut mapper = Mapper::new();
        let at = SystemTime::UNIX_EPOCH;
        let (key, _) = mapper.begin_turn(&UserMessage::default(), at).unwrap();
        assert!(mapper.begin_turn(&UserMessage::default(), at).is_none());
        assert!(!mapper.prompt_sent(&key), "nobody asked to stop it");
        assert!(mapper.begin_turn(&UserMessage::default(), at).is_none());
        assert!(!mapper.prompt_answered("user-other"));
        assert!(mapper.turn.is_running());
        assert!(mapper.prompt_answered(&key) && mapper.turn.is_idle());
        assert!(!mapper.prompt_answered(&key), "it ended already");
    }

    #[test]
    fn an_answer_before_the_prompt_counts_as_sent_ends_the_turn_for_good() {
        let mut mapper = Mapper::new();
        let (key, _) = mapper
            .begin_turn(&UserMessage::default(), SystemTime::UNIX_EPOCH)
            .unwrap();
        assert!(mapper.prompt_answered(&key));
        assert!(!mapper.prompt_sent(&key));
        assert!(mapper.turn.is_idle());
    }

    #[test]
    fn a_stop_before_the_prompt_went_out_is_due_once_it_did() {
        let mut mapper = Mapper::new();
        assert!(mapper.turn.reserve());
        mapper.turn.stop_once_begun();
        let (key, _) = mapper
            .begin_turn(&UserMessage::default(), SystemTime::UNIX_EPOCH)
            .unwrap();
        assert!(mapper.prompt_sent(&key));
        assert!(mapper.turn.is_running());
    }

    #[test]
    fn a_failure_beside_the_turn_leaves_the_turn_running() {
        let mut mapper = Mapper::new();
        let at = SystemTime::UNIX_EPOCH;
        let (key, _) = mapper.begin_turn(&UserMessage::default(), at).unwrap();
        mapper.prompt_sent(&key);
        mapper.error(ErrorKind::Other, "the answer could not be sent".into(), at);
        assert!(mapper.turn.is_running());
        assert!(mapper.begin_turn(&UserMessage::default(), at).is_none());
    }
}
