//! How the server's events change the thread (E147); the crate documentation has the table this follows. Text and
//! reasoning are keyed by their assistant message and ordinal, tools by their message and call id, so a session
//! continuing a thread another one filled never overwrites its entries; what the thread model has no place for is
//! ignored, never guessed at.
#![deny(clippy::indexing_slicing)]

mod cards;
mod history;
mod payload;
mod rebuilt;
mod usage;

use std::collections::HashMap;
use std::time::SystemTime;

use ide_agent_core::Turn;
pub(crate) use ide_agent_core::json::str_field as text;
use ide_agent_core::json::{read, with_details};
use ide_agent_core::mapping::Keys;
use ide_thread::{
    Activity, AgentMessage, EntryKind, ErrorKind, InfoLevel, Notice, Status, Thought, ToolCall, ToolOutput, ToolPatch,
    ToolStatus, Update, UserMessage,
};
use serde_json::Value;

use crate::capabilities::{Capabilities, ModelRef};
use payload::{Envelope, EventData, SessionInfo, StructuredError};

pub(crate) use ide_agent_core::mapping::put;
pub(crate) use rebuilt::{Live, newest, rebuilt};
pub(crate) use usage::rate_limits;

/// The most command output a card keeps while it streams; older output is dropped from the front.
const OUTPUT_LIMIT: usize = 512 * 1024;

/// A tool call the mapper has seen begin.
#[derive(Debug, Clone, PartialEq)]
struct Tool {
    key: String,
    name: String,
    input: Value,
}

/// The last `OUTPUT_LIMIT` bytes of `output`, starting at a whole character.
fn output_tail(output: &str) -> &str {
    let Some(mut cut) = output.len().checked_sub(OUTPUT_LIMIT) else {
        return output;
    };
    while !output.is_char_boundary(cut) {
        cut += 1;
    }
    &output[cut..]
}

/// Turns what the server reports into changes of the thread.
#[derive(Debug, Default)]
pub struct Mapper {
    keys: Keys,
    session: Option<String>,
    /// Where the session's own turn stands; the server gives turns no names.
    pub(crate) turn: Turn<()>,
    /// An error notice was shown for the running turn, so its failed end adds no second one.
    failed: bool,
    started: Option<SystemTime>,
    /// The keys of the text and reasoning that stream, with whether each is reasoning.
    open: HashMap<String, bool>,
    tools: HashMap<String, Tool>,
    usage: usage::Tally,
    /// The session compacts its history; nothing else it does meanwhile shows as its activity (E286).
    compacting: bool,
}

impl StructuredError {
    /// The kind of error notice the error stands for.
    pub(crate) fn kind(&self) -> ErrorKind {
        let kind = self.kind.as_deref().unwrap_or_default().to_ascii_lowercase();
        match self.status {
            Some(401 | 403) => ErrorKind::Auth,
            _ if kind.contains("auth") => ErrorKind::Auth,
            _ if kind.contains("context") || kind.contains("length") => ErrorKind::Turn,
            _ if kind.starts_with("tool") || kind.contains("permission") => ErrorKind::Other,
            _ => ErrorKind::Api,
        }
    }

    /// The message, with the body of the provider's answer when it does not hold that already.
    pub(crate) fn text(&self) -> String {
        let message = self.message.as_deref().unwrap_or_default();
        let body = self.response.body.as_deref().filter(|b| !message.contains(b));
        with_details(message, body)
    }
}

fn message_key(data: &EventData, prefix: &str) -> Option<String> {
    let message = data.assistant_message_id.as_deref()?;
    let ordinal = data.ordinal.unwrap_or_default();
    Some(format!("{prefix}:{message}:{ordinal}"))
}

/// The name the cards give the tool, or the permission action, OpenCode calls `tool`.
pub(crate) fn claude_name(tool: &str) -> String {
    cards::card_for(tool, &Value::Null).name
}

/// The thread entry of the tool call `id` of the assistant message `message`.
/// Whether the tool `name` only sets the to-do list, which the thread shows as a list and not as a card, as it
/// does for Claude's `TodoWrite`.
fn is_list(name: &str) -> bool {
    name == "todowrite"
}

/// Names OpenCode's message `id` for the user message `key`, which `revert/stage` takes to drop it and every later
/// one.
pub(crate) fn chain(key: String, id: &str) -> Update {
    Update::Chain {
        key,
        uuid: id.to_string(),
        follows: Some(String::new()),
    }
}

pub(crate) fn tool_key(message: &str, id: &str) -> String {
    format!("tool:{message}:{id}")
}

fn streaming(key: String, at: SystemTime, thought: bool) -> Update {
    let entry = if thought {
        EntryKind::Thought(Thought {
            streaming: true,
            ..Thought::default()
        })
    } else {
        EntryKind::AgentMessage(AgentMessage {
            markdown: Default::default(),
            streaming: true,
        })
    };
    put(key, at, entry)
}

impl Mapper {
    /// A mapper whose own keys carry `origin`, such as the time its session started, so that they differ from those
    /// of every other mapper that filled the same thread.
    pub fn new(origin: u64) -> Mapper {
        Mapper {
            keys: Keys::new(origin),
            ..Mapper::default()
        }
    }

    /// Takes events only for `session`; those of other sessions, such as a subagent's, are left out.
    pub fn set_session(&mut self, session: &str) {
        self.session = Some(session.to_string());
    }

    /// The thread entry of the tool call `call` that has begun and not settled.
    pub(crate) fn tool_entry(&self, call: &str) -> Option<String> {
        self.tools.get(call).map(|t| t.key.clone())
    }

    /// Whether a turn runs, as far as the events said.
    pub fn is_running(&self) -> bool {
        self.turn.is_running()
    }

    pub(crate) fn key(&mut self, prefix: &str) -> String {
        self.keys.next(prefix)
    }

    /// Starts or ends showing the session compacting, which a compaction the user asked for does at once, while the
    /// server runs it outside a turn.
    pub(crate) fn set_compacting(&mut self, on: bool) -> Vec<Update> {
        if self.compacting == on {
            return Vec::new();
        }
        self.compacting = on;
        vec![Update::Activity(on.then_some(Activity::Compacting))]
    }

    /// Ends the text and reasoning that stream now.
    pub(crate) fn settle(&mut self, at: SystemTime) -> Vec<Update> {
        let mut keys: Vec<String> = self.open.drain().map(|(key, _)| key).collect();
        keys.sort();
        ide_agent_core::mapping::finish_all(keys, at)
    }

    /// A message the user sent, which starts a turn; its key comes first.
    pub(crate) fn begin_turn(&mut self, message: &UserMessage, at: SystemTime) -> (String, Vec<Update>) {
        let key = self.key("user");
        self.turn.start(&key);
        self.failed = false;
        let mut out = self.settle(at);
        out.push(put(key.clone(), at, EntryKind::UserMessage(message.clone())));
        out.push(Update::Status(Status::Running));
        (key, out)
    }

    /// A message the user added to the turn; its key comes first.
    pub(crate) fn steered(&mut self, message: &UserMessage, at: SystemTime) -> (String, Vec<Update>) {
        let key = self.key("user");
        (key.clone(), vec![put(key, at, EntryKind::UserMessage(message.clone()))])
    }

    /// The turn is over without the server saying so, such as when the prompt failed or the process ended.
    pub(crate) fn abandon(&mut self, at: SystemTime) -> Vec<Update> {
        self.turn = Turn::Idle;
        self.compacting = false;
        let mut out = self.settle(at);
        let open: Vec<Tool> = self.tools.drain().map(|(_, tool)| tool).collect();
        for tool in open {
            out.push(Update::Tool {
                key: tool.key,
                patch: ToolPatch {
                    status: Some(ToolStatus::Failed),
                    ended: Some(at),
                    ..ToolPatch::default()
                },
            });
        }
        out.push(Update::Activity(None));
        out.push(Update::Status(Status::Idle));
        out
    }

    /// Takes in what the server's `Session.Info`, read after a gap in the event stream, says of the turn: one runs
    /// when the session is busy, and one whose end the gap swallowed is over. A message whose request has no answer
    /// yet waits on, as does one the server has `untouched`.
    pub(crate) fn turn_read(&mut self, info: &Value, untouched: bool) {
        let info: SessionInfo = read(info);
        let busy = match (info.time.busy, info.time.idle) {
            (Some(busy), Some(idle)) => busy > idle,
            (Some(_), None) => true,
            _ => false,
        };
        if busy {
            self.turn.started(());
        } else if !(untouched && matches!(self.turn, Turn::Accepted { .. })) {
            self.turn.ended();
        }
    }

    /// The thread's state after its history was read again: at work while a turn is on its way or runs, else at rest.
    pub(crate) fn resumed(&mut self, at: SystemTime) -> Vec<Update> {
        match self.turn {
            Turn::Idle | Turn::Reserved { .. } => {
                let turn = std::mem::take(&mut self.turn);
                let rests = self.abandon(at);
                self.turn = turn;
                rests
            }
            Turn::Starting { .. } | Turn::Accepted { .. } | Turn::Running { .. } => {
                vec![Update::Status(Status::Running)]
            }
        }
    }

    /// The session's totals as `info` names them.
    pub(crate) fn totals_read(&mut self, info: &Value) -> Vec<Update> {
        let info: SessionInfo = read(info);
        self.usage.totals(info.tokens.as_ref(), info.cost)
    }

    /// A failure to show in the thread, such as a prompt the server refused.
    pub(crate) fn error(&mut self, kind: ErrorKind, message: String, at: SystemTime) -> Vec<Update> {
        let mut out = self.settle(at);
        out.push(self.keys.error(kind, message, at));
        out
    }

    /// Maps one event of the stream, a `V2Event` with its `type` and `data`; `caps` learns what changed about the
    /// session, and the flag says whether it did.
    pub fn event(&mut self, event: &Value, caps: &mut Capabilities, at: SystemTime) -> (Vec<Update>, bool) {
        let envelope: Envelope = read(event);
        // An event counts once it has `data`, even `null`, which reads as data without fields.
        let (Some(kind), Some(data)) = (envelope.kind.as_deref(), event.get("data")) else {
            return (Vec::new(), false);
        };
        let data: EventData = read(data);
        if let (Some(ours), Some(theirs)) = (&self.session, &data.session_id)
            && ours != theirs
        {
            return (Vec::new(), false);
        }
        let at = payload::at(envelope.created, at);
        match kind {
            "session.agent.selected" => return self.agent_selected(&data, caps),
            "session.model.selected" => return self.model_selected(&data, caps),
            _ => {}
        }
        let data = &data;
        let mut updates = match kind {
            "session.execution.started" => self.execution_started(at),
            "session.execution.succeeded" => self.execution_ended(None, at),
            "session.idle" if self.is_running() => self.execution_ended(None, at),
            "session.execution.failed" => self.execution_failed(data, at),
            "session.execution.interrupted" => {
                let reason = data.reason.as_deref().unwrap_or("user");
                self.execution_ended(Some(reason), at)
            }
            "session.step.started" => vec![Update::Activity(Some(Activity::Requesting))],
            "session.step.streamed" => vec![Update::Activity(None)],
            "session.step.ended" => {
                let mut out = vec![Update::Activity(None)];
                out.extend(self.usage.step(data.tokens.as_ref(), data.cost, caps.context_size()));
                out
            }
            "session.step.failed" => self.step_failed(data, caps, at),
            "session.text.started" => self.started(data, at, false),
            "session.reasoning.started" => self.started(data, at, true),
            "session.text.delta" => self.delta(data, at, false),
            "session.reasoning.delta" => self.delta(data, at, true),
            "session.text.ended" => self.ended(data, at, false),
            "session.reasoning.ended" => self.ended(data, at, true),
            "session.tool.input.started" => self.tool_announced(data, at),
            "session.tool.called" => self.tool_called(data, at),
            "session.tool.progress" => self.tool_progress(data),
            "session.tool.success" => self.tool_settled(data, false, at),
            "session.tool.failed" => self.tool_settled(data, true, at),
            "session.retry.scheduled" => self.retry(data, at),
            "session.compaction.started" => {
                self.compacting = true;
                vec![Update::Activity(Some(Activity::Compacting))]
            }
            "session.compaction.ended" => self.compacted(data, at),
            "session.compaction.failed" => {
                self.compacting = false;
                let mut out = vec![Update::Activity(None)];
                out.extend(self.error(ErrorKind::Compaction, data.error.text(), at));
                out
            }
            "session.renamed" => data
                .title
                .clone()
                .filter(|t| !t.is_empty())
                .map(Update::Title)
                .into_iter()
                .collect(),
            "session.usage.updated" => self.usage.totals(data.tokens.as_ref(), data.cost),
            _ => Vec::new(),
        };
        if self.compacting {
            for update in &mut updates {
                if let Update::Activity(activity) = update {
                    *activity = Some(Activity::Compacting);
                }
            }
        }
        (updates, false)
    }

    fn agent_selected(&mut self, data: &EventData, caps: &mut Capabilities) -> (Vec<Update>, bool) {
        let Some(agent) = data.agent.clone() else {
            return (Vec::new(), false);
        };
        caps.agent = Some(agent.clone());
        (vec![Update::Mode(agent)], true)
    }

    fn model_selected(&mut self, data: &EventData, caps: &mut Capabilities) -> (Vec<Update>, bool) {
        let Some(model) = ModelRef::from_json(&data.model) else {
            return (Vec::new(), false);
        };
        let updates = vec![Update::Model(model.id()), Update::Effort(model.variant.clone())];
        caps.model = Some(model);
        (updates, true)
    }

    fn execution_started(&mut self, at: SystemTime) -> Vec<Update> {
        self.turn.started(());
        self.failed = false;
        self.started = Some(at);
        self.usage.turn_started();
        vec![Update::Status(Status::Running)]
    }

    /// The end of the turn; `interrupted` names why the server stopped it.
    fn execution_ended(&mut self, interrupted: Option<&str>, at: SystemTime) -> Vec<Update> {
        let mut out = self.settle(at);
        match interrupted {
            Some("user") => {
                let key = self.key("notice");
                out.push(put(key, at, EntryKind::Notice(Notice::Interrupted)));
            }
            Some(reason) => {
                let key = self.key("notice");
                let stopped = Notice::Stopped {
                    reason: reason.to_string(),
                };
                out.push(put(key, at, EntryKind::Notice(stopped)));
            }
            None => {}
        }
        if self.turn.ended().is_some() {
            let duration = self.started.take().and_then(|s| at.duration_since(s).ok());
            out.extend(self.usage.turn_completed(duration));
        }
        let open: Vec<Tool> = self.tools.drain().map(|(_, tool)| tool).collect();
        for tool in open {
            out.push(Update::Tool {
                key: tool.key,
                patch: ToolPatch {
                    status: Some(if interrupted.is_some() {
                        ToolStatus::Failed
                    } else {
                        ToolStatus::Completed
                    }),
                    ended: Some(at),
                    ..ToolPatch::default()
                },
            });
        }
        self.failed = false;
        out.push(Update::Activity(None));
        // An older turn's end leaves the one that is on its way.
        out.extend(self.turn.rests().then_some(Update::Status(Status::Idle)));
        out
    }

    fn execution_failed(&mut self, data: &EventData, at: SystemTime) -> Vec<Update> {
        let mut out = Vec::new();
        if !self.failed {
            let message = Some(data.error.text())
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| "failed".into());
            out.extend(self.error(data.error.kind(), message, at));
        }
        out.extend(self.execution_ended(None, at));
        out
    }

    fn step_failed(&mut self, data: &EventData, caps: &Capabilities, at: SystemTime) -> Vec<Update> {
        self.failed = true;
        let mut out = vec![Update::Activity(None)];
        out.extend(self.usage.step(data.tokens.as_ref(), data.cost, caps.context_size()));
        out.extend(self.error(data.error.kind(), data.error.text(), at));
        out
    }

    fn started(&mut self, data: &EventData, at: SystemTime, thought: bool) -> Vec<Update> {
        let prefix = if thought { "reasoning" } else { "text" };
        let Some(key) = message_key(data, prefix) else {
            return Vec::new();
        };
        self.open.insert(key.clone(), thought);
        vec![Update::Activity(None), streaming(key, at, thought)]
    }

    fn delta(&mut self, data: &EventData, at: SystemTime, thought: bool) -> Vec<Update> {
        let prefix = if thought { "reasoning" } else { "text" };
        let (Some(key), Some(delta)) = (message_key(data, prefix), data.delta.as_deref()) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if !self.open.contains_key(&key) {
            self.open.insert(key.clone(), thought);
            out.push(streaming(key.clone(), at, thought));
        }
        out.push(Update::Append {
            key,
            text: delta.to_string(),
        });
        out
    }

    fn ended(&mut self, data: &EventData, at: SystemTime, thought: bool) -> Vec<Update> {
        let prefix = if thought { "reasoning" } else { "text" };
        let Some(key) = message_key(data, prefix) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if self.open.remove(&key).is_none() {
            out.push(streaming(key.clone(), at, thought));
        }
        let full = data.text.clone();
        out.push(Update::Finish { key, text: full, at });
        out
    }

    fn tool_ref(data: &EventData) -> Option<(String, String)> {
        let id = data.id.as_deref()?;
        Some((id.to_string(), tool_key(data.assistant_message_id.as_deref()?, id)))
    }

    fn tool_announced(&mut self, data: &EventData, at: SystemTime) -> Vec<Update> {
        let (Some((id, key)), Some(name)) = (Self::tool_ref(data), data.name.as_deref()) else {
            return Vec::new();
        };
        let card = cards::card_for(name, &Value::Null);
        self.tools.insert(
            id.clone(),
            Tool {
                key: key.clone(),
                name: name.to_string(),
                input: Value::Null,
            },
        );
        if is_list(name) {
            return vec![Update::Activity(None)];
        }
        let mut call = ToolCall::new(id, card.name, card.kind);
        call.title = card.title;
        call.started = Some(at);
        vec![Update::Activity(None), put(key, at, EntryKind::ToolCall(call))]
    }

    fn tool_called(&mut self, data: &EventData, at: SystemTime) -> Vec<Update> {
        let Some((id, key)) = Self::tool_ref(data) else {
            return Vec::new();
        };
        let input = data.input.clone();
        let mut out = Vec::new();
        if !self.tools.contains_key(&id) {
            let call = ToolCall::new(id.clone(), "tool", ide_thread::ToolKind::Other);
            out.push(put(key.clone(), at, EntryKind::ToolCall(call)));
        }
        let tool = self.tools.entry(id).or_insert_with(|| Tool {
            key: key.clone(),
            name: "tool".into(),
            input: Value::Null,
        });
        tool.input = input.clone();
        let todos = (tool.name == "todowrite").then(|| cards::todos(&input)).flatten();
        if is_list(&tool.name) {
            return todos
                .map(|list| {
                    vec![
                        Update::Todos(list.clone()),
                        put(format!("todos:{key}"), at, EntryKind::Todos(list)),
                    ]
                })
                .unwrap_or_default();
        }
        let card = cards::card_for(&tool.name, &input);
        let patch = ToolPatch {
            input: Some(input),
            title: Some(card.title),
            view: Some(card.view).filter(|v| *v != ide_thread::ToolView::Other),
            status: Some(ToolStatus::InProgress),
            started: Some(at),
            ..ToolPatch::default()
        };
        out.push(Update::Tool {
            key: key.clone(),
            patch,
        });
        if let Some(list) = todos {
            out.push(Update::Todos(list.clone()));
            out.push(put(format!("todos:{key}"), at, EntryKind::Todos(list)));
        }
        out
    }

    fn tool_progress(&mut self, data: &EventData) -> Vec<Update> {
        let Some((id, _)) = Self::tool_ref(data) else {
            return Vec::new();
        };
        let Some(tool) = self.tools.get(&id).filter(|t| !is_list(&t.name)) else {
            return Vec::new();
        };
        let Some(output) = data.metadata.output.as_deref() else {
            return Vec::new();
        };
        let patch = ToolPatch {
            output: Some(ToolOutput::Terminal {
                stdout: output_tail(output).into(),
                stderr: String::new(),
                interrupted: false,
            }),
            ..ToolPatch::default()
        };
        vec![Update::Tool {
            key: tool.key.clone(),
            patch,
        }]
    }

    fn tool_settled(&mut self, data: &EventData, failed: bool, at: SystemTime) -> Vec<Update> {
        let Some((id, key)) = Self::tool_ref(data) else {
            return Vec::new();
        };
        let tool = self.tools.remove(&id);
        if tool.as_ref().is_some_and(|t| is_list(&t.name)) {
            return Vec::new();
        }
        let (name, input) = tool.map_or(("tool".to_string(), Value::Null), |t| (t.name, t.input));
        let output = if failed {
            let message = cards::content_text(&data.content).unwrap_or_else(|| data.error.text());
            Some(ToolOutput::Text(message))
        } else {
            cards::output(&name, &input, &data.content, &data.metadata)
        };
        let patch = ToolPatch {
            status: Some(if failed {
                ToolStatus::Failed
            } else {
                ToolStatus::Completed
            }),
            output,
            pictures: Some(cards::pictures(&data.content)).filter(|pictures| !pictures.is_empty()),
            ended: Some(at),
            ..ToolPatch::default()
        };
        vec![Update::Tool { key, patch }]
    }

    fn retry(&mut self, data: &EventData, at: SystemTime) -> Vec<Update> {
        let attempt = data.attempt.unwrap_or(1);
        let key = format!("retry:{}", data.assistant_message_id.as_deref().unwrap_or_default());
        let notice = Notice::Info {
            level: InfoLevel::Warning,
            text: format!("{} ({attempt})", data.error.text()),
        };
        vec![put(key, at, EntryKind::Notice(notice))]
    }

    fn compacted(&mut self, data: &EventData, at: SystemTime) -> Vec<Update> {
        self.compacting = false;
        let notice = Notice::Compaction {
            manual: data.reason.as_deref() == Some("manual"),
            tokens_before: self.usage.context_used().unwrap_or_default(),
            tokens_after: None,
        };
        let key = self.key("compaction");
        vec![Update::Activity(None), put(key, at, EntryKind::Notice(notice))]
    }
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use serde_json::json;

    use super::*;

    #[test]
    fn streamed_command_output_keeps_its_last_part_from_a_whole_character() {
        assert_eq!(output_tail("short"), "short");
        let long = format!("{}ä{}", "x".repeat(10), "y".repeat(OUTPUT_LIMIT - 1));
        assert_eq!(output_tail(&long), "y".repeat(OUTPUT_LIMIT - 1));
        let mut mapper = Mapper::new(1);
        let mut caps = Capabilities::default();
        let event = |kind: &str, data: Value| json!({"type": kind, "data": data});
        let tool = json!({"id": "call_1", "assistantMessageID": "msg_1", "name": "shell"});
        mapper.event(&event("session.tool.input.started", tool), &mut caps, UNIX_EPOCH);
        let progress = json!({"id": "call_1", "assistantMessageID": "msg_1", "metadata": {"output": long}});
        let (updates, _) = mapper.event(&event("session.tool.progress", progress), &mut caps, UNIX_EPOCH);
        let [Update::Tool { key, patch }] = updates.as_slice() else {
            panic!("{updates:?}")
        };
        assert_eq!(key, "tool:msg_1:call_1");
        assert!(matches!(&patch.output, Some(ToolOutput::Terminal { stdout, .. }) if stdout.len() == OUTPUT_LIMIT - 1));
    }

    #[test]
    fn a_turn_the_gap_swallowed_ends_and_a_message_on_its_way_waits_on() {
        let (idle, busy) = (json!({"time": {"idle": 2}}), json!({"time": {"busy": 3, "idle": 2}}));
        let mut mapper = Mapper::new(1);
        let (key, _) = mapper.begin_turn(&UserMessage::default(), UNIX_EPOCH);
        let read = |mapper: &mut Mapper, info: &Value, untouched: bool| {
            mapper.turn_read(info, untouched);
            mapper.resumed(UNIX_EPOCH)
        };
        let waits = read(&mut mapper, &idle, false);
        assert!(waits.contains(&Update::Status(Status::Running)), "{waits:?}");
        assert!(mapper.turn.answered(&key, ()));
        let waits = read(&mut mapper, &idle, true);
        assert!(waits.contains(&Update::Status(Status::Running)), "{waits:?}");
        let ended = read(&mut mapper, &idle, false);
        assert!(ended.contains(&Update::Status(Status::Idle)), "{ended:?}");
        assert!(mapper.turn.is_idle());
        read(&mut mapper, &busy, false);
        assert!(mapper.is_running());
    }

    #[test]
    fn deltas_open_their_entry_once() {
        let mut mapper = Mapper::new(1);
        let mut caps = Capabilities::default();
        let delta = json!({"type": "session.text.delta",
            "data": {"assistantMessageID": "msg_1", "ordinal": 0, "delta": "a"}});
        let (first, _) = mapper.event(&delta, &mut caps, UNIX_EPOCH);
        let (second, _) = mapper.event(&delta, &mut caps, UNIX_EPOCH);
        assert_eq!(first.len(), 2);
        assert!(
            matches!(second.as_slice(), [Update::Append { key, text: appended }] if key == "text:msg_1:0" && appended == "a")
        );
    }

    #[test]
    fn a_compaction_stays_the_activity_until_it_ended_whatever_runs_meanwhile() {
        let mut mapper = Mapper::new(1);
        let mut caps = Capabilities::default();
        let mut on = |mapper: &mut Mapper, kind: &str| {
            let event = json!({"type": kind, "data": {"assistantMessageID": "msg_1"}});
            mapper.event(&event, &mut caps, UNIX_EPOCH).0
        };
        assert_eq!(
            mapper.set_compacting(true),
            [Update::Activity(Some(Activity::Compacting))]
        );
        assert!(mapper.set_compacting(true).is_empty(), "once");
        for kind in [
            "session.compaction.started",
            "session.step.started",
            "session.step.ended",
        ] {
            let updates = on(&mut mapper, kind);
            assert!(
                updates.contains(&Update::Activity(Some(Activity::Compacting))),
                "{kind}: {updates:?}"
            );
        }
        let ended = on(&mut mapper, "session.compaction.ended");
        assert!(ended.contains(&Update::Activity(None)));
        assert!(on(&mut mapper, "session.step.started").contains(&Update::Activity(Some(Activity::Requesting))));
        mapper.set_compacting(true);
        let failed = on(&mut mapper, "session.compaction.failed");
        assert!(failed.contains(&Update::Activity(None)));
        mapper.set_compacting(true);
        assert!(mapper.abandon(UNIX_EPOCH).contains(&Update::Activity(None)));
        assert!(mapper.set_compacting(false).is_empty(), "abandoning ended it");
    }

    #[test]
    fn an_event_counts_once_it_has_data_whatever_its_shape() {
        let mut mapper = Mapper::new(1);
        let mut caps = Capabilities::default();
        let mut on = |event: Value| mapper.event(&event, &mut caps, UNIX_EPOCH).0;
        assert!(on(json!({"type": "session.execution.started"})).is_empty());
        assert_eq!(
            on(json!({"type": "session.execution.started", "data": null})),
            [Update::Status(Status::Running)]
        );
        let failed = on(json!({"type": "session.execution.failed", "data": {"error": "boom"}}));
        assert!(
            failed
                .iter()
                .any(|u| matches!(u, Update::Put { entry: EntryKind::Notice(Notice::Error {
            kind: ErrorKind::Api, message }), .. } if message == "failed"))
        );
        let auth = on(json!({"type": "session.step.failed", "created": 5,
            "data": {"error": {"type": "x", "status": 403, "message": "No", "response": {"body": "tier"}}}}));
        assert!(
            auth.iter()
                .any(|u| matches!(u, Update::Put { entry: EntryKind::Notice(Notice::Error {
            kind: ErrorKind::Auth, message }), .. } if message == "No\ntier"))
        );
        let other = on(
            json!({"type": "session.text.delta", "data": {"sessionID": 3, "assistantMessageID": "m",
            "ordinal": "1", "delta": "a"}}),
        );
        assert!(matches!(other.as_slice(), [_, Update::Append { key, .. }] if key == "text:m:0"));
    }

    #[test]
    fn a_stored_answer_shows_only_an_object_error_and_the_turn_end_any_other() {
        let mut mapper = Mapper::new(1);
        let messages = [
            json!({"id": "a", "type": "assistant", "error": "boom", "content": [5, {"type": "text", "text": "hi"}]}),
            json!({"id": "i", "type": "idle", "outcome": "failed", "error": "boom"}),
        ];
        let updates = mapper.history(&messages, UNIX_EPOCH);
        let notices: Vec<_> = updates
            .iter()
            .filter_map(|u| match u {
                Update::Put {
                    key,
                    entry: EntryKind::Notice(Notice::Error { kind, .. }),
                    ..
                } => Some((key.clone(), kind.clone())),
                Update::Put {
                    key,
                    entry: EntryKind::AgentMessage(_),
                    ..
                } => Some((key.clone(), ErrorKind::Other)),
                _ => None,
            })
            .collect();
        assert_eq!(
            notices,
            [
                (Some("text:a:0".into()), ErrorKind::Other),
                (Some("idle:i".into()), ErrorKind::Api)
            ]
        );
    }
}
