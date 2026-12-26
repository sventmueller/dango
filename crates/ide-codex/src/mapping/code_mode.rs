//! Shell commands of code mode the server sends no item for. Models whose `tool_mode` is `code_mode_only` run
//! commands from a script tool (`tools.exec_command`); the server reports most of them as `commandExecution` items,
//! but none for a command the sandbox refused. `thread/start` with `experimentalRawEvents` also sends the model's
//! own items as `rawResponseItem/completed`, so a script call that ended without an item for one of its commands
//! becomes a command card here.

use std::time::SystemTime;

use ide_agent_core::json::{lenient, read};
use ide_thread::{EntryKind, Update};
use serde::Deserialize;
use serde_json::Value;

use super::{cards, item_key, put};
use crate::protocol::{RawItemNotification, RawOutput};

/// What a script prints for an `exec_command` result it passes to `text(JSON.stringify(..))`.
#[derive(Debug, Default, Deserialize)]
struct Printed {
    #[serde(default, deserialize_with = "lenient")]
    output: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    exit_code: Option<i64>,
}

/// A script call that has not ended, with its commands and whether an item came for each.
#[derive(Debug)]
struct Script {
    call: String,
    turn: String,
    commands: Vec<(String, bool)>,
}

/// The script calls of code mode that run.
#[derive(Debug, Default)]
pub(super) struct CodeMode {
    running: Vec<Script>,
}

impl CodeMode {
    /// A `rawResponseItem/completed` notification: a script call starts, or its output ends it.
    pub(super) fn raw_item(&mut self, params: &Value, at: SystemTime) -> Vec<Update> {
        let note: RawItemNotification = read(params);
        let (Some(turn), Some(item)) = (note.turn_id, note.item) else {
            return Vec::new();
        };
        match item.kind.as_deref() {
            Some("custom_tool_call") => {
                let script = item.input.as_deref().unwrap_or_default();
                if let Some(call) = item.call_id.filter(|_| script.contains("exec_command")) {
                    self.running.push(Script {
                        call,
                        turn,
                        commands: commands(script).into_iter().map(|c| (c, false)).collect(),
                    });
                }
                Vec::new()
            }
            Some("custom_tool_call_output") => {
                let Some(index) = self.running.iter().position(|s| Some(&s.call) == item.call_id.as_ref()) else {
                    return Vec::new();
                };
                let script = self.running.remove(index);
                let unseen: Vec<&str> = script
                    .commands
                    .iter()
                    .filter(|(_, seen)| !seen)
                    .map(|(c, _)| c.as_str())
                    .collect();
                if unseen.is_empty() {
                    return Vec::new();
                }
                let output = output(&item.output);
                // The script goes on, and the server reports a command that does not end at once itself.
                if output.starts_with("Script running") {
                    return Vec::new();
                }
                let state = if refused(&output) { "failed" } else { "completed" };
                let mut card = cards::command(&unseen.join("\n"), "", &[], state, Some(&output), None);
                card.id = script.call.clone();
                vec![put(
                    item_key(&script.turn, &script.call),
                    at,
                    EntryKind::ToolCall(card.call(at, true)),
                )]
            }
            _ => Vec::new(),
        }
    }

    /// A `commandExecution` item started, so the script command it runs has its card.
    pub(super) fn reported(&mut self, line: &str) {
        let line = unquoted(line);
        let found = self
            .running
            .iter_mut()
            .flat_map(|s| s.commands.iter_mut())
            .find(|(command, seen)| !seen && line.contains(&unquoted(command)));
        if let Some((_, seen)) = found {
            *seen = true;
        }
    }

    /// The turn ended; a script call that never got its output is not shown.
    pub(super) fn clear(&mut self) {
        self.running.clear();
    }
}

/// `command` without quotes and backslashes, which the server sets anew for the shell it names.
fn unquoted(command: &str) -> String {
    command.replace(['\\', '"', '\''], "")
}

/// The commands a script passes as `cmd` to `tools.exec_command`, as JavaScript string literals.
fn commands(script: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = script;
    while let Some(at) = rest.find("exec_command") {
        rest = &rest[at + "exec_command".len()..];
        let Some(key) = rest.find("cmd") else { break };
        let after = rest[key + 3..].trim_start_matches(['"', '\'']).trim_start();
        let Some(value) = after.strip_prefix(':') else {
            continue;
        };
        if let Some((command, tail)) = literal(value.trim_start()) {
            found.push(command);
            rest = tail;
        }
    }
    found
}

/// The string literal `text` starts with, decoded, and what follows it.
fn literal(text: &str) -> Option<(String, &str)> {
    let quote = text.chars().next().filter(|c| matches!(c, '"' | '\'' | '`'))?;
    let mut out = String::new();
    let mut chars = text.char_indices().skip(1);
    while let Some((at, c)) = chars.next() {
        match c {
            '\\' => match chars.next()?.1 {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                other => out.push(other),
            },
            c if c == quote => return Some((out, &text[at + 1..])),
            c => out.push(c),
        }
    }
    None
}

/// What the script printed, without the server's header and with a printed `exec_command` result unwrapped.
fn output(value: &RawOutput) -> String {
    let parts: Vec<&str> = match value {
        RawOutput::Parts(parts) => parts.iter().filter_map(|p| p.text.as_deref()).collect(),
        RawOutput::Text(text) => vec![text.as_str()],
        RawOutput::None => Vec::new(),
    };
    parts
        .iter()
        .filter(|p| !p.starts_with("Script completed"))
        .map(|p| {
            // Printed text that is no JSON shows as it is.
            serde_json::from_str::<Value>(p)
                .ok()
                .and_then(|v| {
                    let printed: Printed = read(&v);
                    let output = printed.output?;
                    Some(match printed.exit_code {
                        Some(code) => format!("{output}exit_code={code}"),
                        None => output,
                    })
                })
                .unwrap_or_else(|| (*p).to_string())
        })
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// Whether the output tells of a command that failed or that the sandbox refused.
fn refused(output: &str) -> bool {
    let code = output
        .lines()
        .rev()
        .find_map(|l| l.trim().strip_prefix("exit_code="))
        .and_then(|c| c.parse::<i64>().ok());
    match code {
        Some(code) => code != 0,
        None => output.to_lowercase().contains("operation not permitted"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_thread::{ToolOutput, ToolStatus};
    use serde_json::json;

    fn call(id: &str, script: &str) -> Value {
        json!({"threadId": "t", "turnId": "u", "item": {"type": "custom_tool_call", "call_id": id, "name": "exec",
            "input": script}})
    }

    fn output_of(id: &str, printed: &str) -> Value {
        json!({"threadId": "t", "turnId": "u", "item": {"type": "custom_tool_call_output", "call_id": id,
            "output": [{"type": "input_text", "text": "Script completed\nWall time 0.0 seconds\nOutput:\n"},
                {"type": "input_text", "text": printed}]}})
    }

    #[test]
    fn a_refused_command_without_an_item_becomes_a_failed_card() {
        let mut mode = CodeMode::default();
        let at = SystemTime::UNIX_EPOCH;
        let script = "const r = await tools.exec_command({cmd:\"touch '/home/x'\"});\ntext(r.output);";
        assert!(mode.raw_item(&call("c1", script), at).is_empty());
        let updates = mode.raw_item(&output_of("c1", "touch: /home/x: Operation not permitted\n"), at);
        let [
            Update::Put {
                key,
                entry: EntryKind::ToolCall(card),
                ..
            },
        ] = updates.as_slice()
        else {
            panic!("one card expected: {updates:?}");
        };
        assert_eq!(key.as_deref(), Some("item:u:c1"));
        assert_eq!(card.title, "touch '/home/x'");
        assert_eq!(card.status, ToolStatus::Failed);
        let Some(ToolOutput::Terminal { stdout, .. }) = &card.output else {
            panic!("terminal output expected");
        };
        assert_eq!(stdout.to_string(), "touch: /home/x: Operation not permitted");
    }

    #[test]
    fn a_command_the_server_reported_gets_no_second_card() {
        let mut mode = CodeMode::default();
        let at = SystemTime::UNIX_EPOCH;
        mode.raw_item(
            &call("c2", "await tools.exec_command({ \"cmd\": 'echo \\'hi\\'' })"),
            at,
        );
        mode.reported("/bin/zsh -lc \"echo 'hi'\"");
        assert!(mode.raw_item(&output_of("c2", "hi\nexit_code=0"), at).is_empty());
    }

    #[test]
    fn a_command_the_server_quotes_anew_gets_no_second_card() {
        let mut mode = CodeMode::default();
        let at = SystemTime::UNIX_EPOCH;
        let script = r"text(await tools.exec_command({cmd:`printf '%s\\n' 'a' >> r.txt`}))";
        mode.raw_item(&call("c5", script), at);
        mode.reported(r#"/bin/zsh -lc "printf '%s\\n' 'a' >> r.txt""#);
        assert!(mode.raw_item(&output_of("c5", "a"), at).is_empty());
    }

    #[test]
    fn a_script_that_still_runs_gets_no_card() {
        let mut mode = CodeMode::default();
        let at = SystemTime::UNIX_EPOCH;
        mode.raw_item(&call("c6", "text(await tools.exec_command({cmd:'sleep 60'}))"), at);
        let running = json!({"threadId": "t", "turnId": "u", "item": {"type": "custom_tool_call_output",
            "call_id": "c6", "output": "Script running with cell ID 2\nWall time 31.0 seconds\nOutput:\n"}});
        assert!(mode.raw_item(&running, at).is_empty());
    }

    #[test]
    fn a_script_without_a_command_and_a_printed_result_are_read() {
        let mut mode = CodeMode::default();
        let at = SystemTime::UNIX_EPOCH;
        mode.raw_item(&call("c3", "text('no command')"), at);
        assert!(mode.raw_item(&output_of("c3", "no command"), at).is_empty());
        mode.raw_item(
            &call(
                "c4",
                "text(JSON.stringify(await tools.exec_command({cmd:`echo ok > r.txt`})))",
            ),
            at,
        );
        let printed = r#"{"exit_code":1,"output":"zsh:1: operation not permitted: r.txt\n"}"#;
        let updates = mode.raw_item(&output_of("c4", printed), at);
        let [
            Update::Put {
                entry: EntryKind::ToolCall(card),
                ..
            },
        ] = updates.as_slice()
        else {
            panic!("one card expected: {updates:?}");
        };
        assert_eq!(card.title, "echo ok > r.txt");
        assert_eq!(card.status, ToolStatus::Failed);
    }
}
