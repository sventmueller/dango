//! The conversation of a resumed session, as `GET /api/session/{id}/message` lists its `Session.Message.Info`s.

use std::time::SystemTime;

use ide_agent_core::json::read;
use ide_thread::{AgentMessage, EntryKind, ErrorKind, Notice, Thought, ToolCall, ToolStatus, Update, UserMessage};
use serde_json::Value;

use super::payload::{StoredMessage, StoredPart, at};
use super::{Mapper, cards, put, tool_key};

impl Mapper {
    /// The thread's entries for `messages`, oldest first: what the thread showed goes first. While a turn runs, the
    /// calls the messages leave open run on; without one they were cut off.
    pub(crate) fn history(&mut self, messages: &[Value], at: SystemTime) -> Vec<Update> {
        let mut out = vec![Update::Clear];
        // A failed answer and the turn's end both store the error, which the live stream shows once.
        let mut answer_failed = false;
        for message in messages {
            let message: StoredMessage = read(message);
            let Some(id) = message.id.as_deref() else {
                continue;
            };
            let created = self::at(message.time.created, at);
            match message.kind.as_deref() {
                Some("user") => {
                    let user = UserMessage {
                        text: message.text.clone().unwrap_or_default(),
                        message_id: Some(id.to_string()),
                        ..UserMessage::default()
                    };
                    out.push(put(format!("user:{id}"), created, EntryKind::UserMessage(user)));
                    out.push(super::chain(format!("user:{id}"), id));
                    answer_failed = false;
                }
                Some("assistant") => {
                    answer_failed |= message.error.as_ref().is_some_and(|e| e.structured);
                    out.extend(self.assistant(&message, id, created));
                }
                Some("compaction") if message.status.as_deref() == Some("completed") => {
                    let notice = Notice::Compaction {
                        manual: message.reason.as_deref() == Some("manual"),
                        tokens_before: message.tokens.as_ref().map(|t| t.tokens().total()).unwrap_or_default(),
                        tokens_after: None,
                    };
                    out.push(put(format!("compaction:{id}"), created, EntryKind::Notice(notice)));
                }
                Some("idle") => {
                    if !(answer_failed && message.outcome.as_deref() == Some("failed")) {
                        out.extend(idle(&message, id, created));
                    }
                    answer_failed = false;
                }
                Some("shell") => out.push(shell(&message, id, created)),
                _ => {}
            }
        }
        out
    }

    fn assistant(&mut self, message: &StoredMessage, id: &str, created: SystemTime) -> Vec<Update> {
        let completed = at(message.time.completed, created);
        let mut out = Vec::new();
        // The stream counts the texts and the reasoning of a message apart, each from zero, which the keys follow.
        let (mut texts, mut thoughts) = (0_u64, 0_u64);
        for part in message.content.iter() {
            let body = part.text.clone().unwrap_or_default();
            match part.kind.as_deref() {
                Some("text") => {
                    let entry = EntryKind::AgentMessage(AgentMessage {
                        markdown: body.as_str().into(),
                        streaming: false,
                    });
                    out.push(put(format!("text:{id}:{texts}"), created, entry));
                    texts += 1;
                }
                Some("reasoning") => {
                    let key = format!("reasoning:{id}:{thoughts}");
                    thoughts += 1;
                    let thought = Thought {
                        text: body.as_str().into(),
                        streaming: true,
                        ..Thought::default()
                    };
                    out.push(put(
                        key.clone(),
                        at(part.time.created, created),
                        EntryKind::Thought(thought),
                    ));
                    out.push(Update::Finish {
                        key,
                        text: Some(body),
                        at: at(part.time.completed, completed),
                    });
                }
                Some("tool") => out.extend(self.stored_tool(part, id, created)),
                _ => {}
            }
        }
        if let Some(error) = message.error.as_ref().filter(|e| e.structured) {
            out.extend(self.error(error.error.kind(), error.error.text(), completed));
        }
        out
    }

    fn stored_tool(&mut self, part: &StoredPart, message: &str, created: SystemTime) -> Vec<Update> {
        let (Some(call_id), Some(name)) = (part.id.as_deref(), part.name.as_deref()) else {
            return Vec::new();
        };
        let state = &part.state;
        let input = state.input.clone();
        let card = cards::card_for(name, &input);
        let mut call = ToolCall::new(call_id, card.name, card.kind);
        call.title = card.title;
        call.view = card.view;
        call.started = Some(at(part.time.created, created));
        call.status = match state.status.as_deref() {
            Some("completed") => ToolStatus::Completed,
            Some("running") if self.is_running() => ToolStatus::InProgress,
            Some("streaming") if self.is_running() => ToolStatus::Pending,
            // One that never settled was cut off by the end of its turn.
            _ => ToolStatus::Failed,
        };
        let key = tool_key(message, call_id);
        if matches!(call.status, ToolStatus::Completed | ToolStatus::Failed) {
            call.ended = Some(at(part.time.completed, created));
            self.tools.remove(call_id);
        } else {
            self.tools.entry(call_id.to_owned()).or_insert_with(|| super::Tool {
                key: key.clone(),
                name: name.to_owned(),
                input: input.clone(),
            });
        }
        call.set_pictures(cards::pictures(&state.content));
        call.output = if call.status == ToolStatus::Failed {
            Some(ide_thread::ToolOutput::Text(
                cards::content_text(&state.content).unwrap_or_else(|| state.error.text()),
            ))
        } else {
            cards::output(name, &input, &state.content, &state.metadata)
        };
        if name == "todowrite" {
            return cards::todos(&input)
                .map(|list| {
                    vec![
                        Update::Todos(list.clone()),
                        put(format!("todos:{key}"), created, EntryKind::Todos(list)),
                    ]
                })
                .unwrap_or_default();
        }
        call.input = input;
        vec![put(key, call.started.unwrap_or(created), EntryKind::ToolCall(call))]
    }
}

fn idle(message: &StoredMessage, id: &str, created: SystemTime) -> Vec<Update> {
    match message.outcome.as_deref() {
        Some("interrupted") => vec![put(
            format!("idle:{id}"),
            created,
            EntryKind::Notice(Notice::Interrupted),
        )],
        Some("failed") => {
            let error = message.error.as_ref();
            let text = Some(error.map(|e| e.error.text()).unwrap_or_default())
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| "failed".into());
            let notice = Notice::Error {
                kind: error.map_or(ErrorKind::Turn, |e| e.error.kind()),
                message: text,
            };
            vec![put(format!("idle:{id}"), created, EntryKind::Notice(notice))]
        }
        _ => Vec::new(),
    }
}

/// A shell command the user ran in the session, as the card a command of the agent gets.
fn shell(message: &StoredMessage, id: &str, created: SystemTime) -> Update {
    let input = serde_json::json!({"command": message.command.as_deref().unwrap_or_default()});
    let card = cards::card_for("shell", &input);
    let mut call = ToolCall::new(id, card.name, card.kind);
    call.title = card.title;
    call.view = card.view;
    call.input = input;
    call.status = match message.status.as_deref() {
        Some("exited") => ToolStatus::Completed,
        Some("running") => ToolStatus::InProgress,
        _ => ToolStatus::Failed,
    };
    call.output = message
        .output
        .output
        .as_deref()
        .map(|stdout| ide_thread::ToolOutput::Terminal {
            stdout: stdout.into(),
            stderr: String::new(),
            interrupted: false,
        });
    call.started = Some(created);
    put(format!("shell:{id}"), created, EntryKind::ToolCall(call))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn errors(updates: &[Update]) -> usize {
        updates
            .iter()
            .filter(|u| {
                matches!(
                    u,
                    Update::Put {
                        entry: EntryKind::Notice(Notice::Error { .. }),
                        ..
                    }
                )
            })
            .count()
    }

    #[test]
    fn a_failed_answer_shows_its_error_once_though_the_turn_end_stores_it_too() {
        let error = json!({"type": "provider.auth", "message": "Not in your tier", "status": 403});
        let turn = |n: u32, answer_error: Option<&Value>| {
            let mut answer = json!({"id": format!("a{n}"), "type": "assistant", "time": {"created": n}, "content": []});
            if let Some(e) = answer_error {
                answer["error"] = e.clone();
            }
            vec![
                json!({"id": format!("u{n}"), "type": "user", "time": {"created": n}, "text": "Go"}),
                answer,
                json!({"id": format!("i{n}"), "type": "idle", "time": {"created": n}, "outcome": "failed", "error": error}),
            ]
        };
        let mut mapper = Mapper::new(1);
        let both = turn(1, Some(&error));
        assert_eq!(errors(&mapper.history(&both, SystemTime::UNIX_EPOCH)), 1);
        let end_only = turn(2, None);
        assert_eq!(errors(&mapper.history(&end_only, SystemTime::UNIX_EPOCH)), 1);
        let two: Vec<Value> = both.into_iter().chain(end_only).collect();
        assert_eq!(errors(&mapper.history(&two, SystemTime::UNIX_EPOCH)), 2);
    }
}
