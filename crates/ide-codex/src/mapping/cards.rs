//! Tool items as cards: commands, file changes, MCP and dynamic tool calls, web searches, viewed images and
//! subagent calls.

use std::time::{Duration, SystemTime};

use ide_thread::{Picture, ToolCall, ToolKind, ToolOutput, ToolPatch, ToolStatus, ToolView};
use serde_json::{Value, json};

use crate::protocol::{CommandAction, ContentPart, FileChange, Item, text};
use ide_agent_core::diff;

/// What a card shows of a tool item at one point of its life.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Card {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) kind: ToolKind,
    pub(crate) title: String,
    pub(crate) input: Value,
    pub(crate) view: ToolView,
    pub(crate) status: ToolStatus,
    pub(crate) output: Option<ToolOutput>,
    pub(crate) pictures: Vec<Picture>,
    pub(crate) elapsed: Option<Duration>,
}

/// The card status for the item status `status`; a declined command or change counts as failed.
fn status(status: &str) -> ToolStatus {
    match status {
        "completed" => ToolStatus::Completed,
        "failed" | "declined" | "interrupted" => ToolStatus::Failed,
        _ => ToolStatus::InProgress,
    }
}

impl Card {
    fn new(name: &str, kind: ToolKind, title: String, input: Value, view: ToolView, state: &str) -> Card {
        Card {
            id: String::new(),
            name: name.to_string(),
            kind,
            title,
            input,
            view,
            status: status(state),
            output: None,
            pictures: Vec::new(),
            elapsed: None,
        }
    }

    pub(crate) fn is_over(&self) -> bool {
        matches!(self.status, ToolStatus::Completed | ToolStatus::Failed)
    }

    /// The card as a new entry that started at `at` and, when `ended`, also ended then.
    pub(crate) fn call(self, at: SystemTime, ended: bool) -> ToolCall {
        let status = if ended && !self.is_over() {
            ToolStatus::Completed
        } else {
            self.status
        };
        let mut call = ToolCall::new(self.id, self.name, self.kind);
        call.title = self.title;
        call.status = status;
        call.input = self.input;
        call.view = self.view;
        call.output = self.output;
        call.set_pictures(self.pictures);
        call.started = Some(at);
        call.ended = ended.then_some(at);
        call.elapsed = self.elapsed;
        call
    }

    /// The change to the card of the same item when it completed at `at`.
    pub(crate) fn patch(self, at: SystemTime) -> ToolPatch {
        let status = if self.is_over() {
            self.status
        } else {
            ToolStatus::Completed
        };
        ToolPatch {
            input: Some(self.input),
            title: Some(self.title),
            view: Some(self.view).filter(|v| *v != ToolView::Other),
            status: Some(status),
            output: self.output,
            pictures: Some(self.pictures).filter(|pictures| !pictures.is_empty()),
            ended: Some(at),
            elapsed: self.elapsed,
            ..ToolPatch::default()
        }
    }
}

/// The command in `line` when it only runs one in a login shell, as the server names every command it starts.
fn without_shell(line: &str) -> String {
    let inner = line.split_once(" -lc ").and_then(|(shell, rest)| {
        let name = shell.rsplit('/').next()?;
        matches!(name, "zsh" | "bash" | "sh").then(|| one_word(rest))?
    });
    inner.unwrap_or_else(|| line.to_string())
}

/// `text` as the shell reads it when it is a single word.
fn one_word(text: &str) -> Option<String> {
    let mut word = String::new();
    let mut quote = None;
    let mut chars = text.trim().chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (None, '\'' | '"') => quote = Some(c),
            (None, '\\') => word.push(chars.next()?),
            (Some('"'), '\\') => match chars.next_if(|next| matches!(next, '"' | '\\' | '$' | '`')) {
                Some(escaped) => word.push(escaped),
                None => word.push(c),
            },
            (None, c) if c.is_whitespace() => return None,
            (_, c) => word.push(c),
        }
    }
    quote.is_none().then_some(word)
}

pub(super) fn command(
    command: &str,
    cwd: &str,
    actions: &[CommandAction],
    state: &str,
    output: Option<&String>,
    elapsed: Option<u64>,
) -> Card {
    let command = without_shell(command);
    let input = json!({"command": command, "cwd": cwd});
    let (kind, view) = match actions {
        [CommandAction::Read { path }] => (
            ToolKind::Read,
            ToolView::Read {
                path: path.clone(),
                offset: None,
                limit: None,
            },
        ),
        [CommandAction::Search { query, path }] => (
            ToolKind::Search,
            ToolView::Search {
                pattern: query.clone().unwrap_or_default(),
                path: path.clone(),
                glob: None,
                results: None,
            },
        ),
        [CommandAction::ListFiles { path }] => (
            ToolKind::Search,
            ToolView::Search {
                pattern: String::new(),
                path: path.clone(),
                glob: None,
                results: None,
            },
        ),
        _ => (
            ToolKind::Execute,
            ToolView::Command {
                command: command.to_string(),
                description: None,
                background: false,
                timeout: None,
            },
        ),
    };
    // Named as Claude Code names its tools, so the cards read the same for every agent.
    let mut card = Card::new("Bash", kind, command.to_string(), input, view, state);
    card.output = output.map(|stdout| ToolOutput::Terminal {
        stdout: stdout.as_str().into(),
        stderr: String::new(),
        interrupted: false,
    });
    card.elapsed = elapsed.map(Duration::from_millis);
    card
}

/// The card of a file change item with `changes`.
pub(crate) fn file_change(changes: &[FileChange], state: &str) -> Card {
    let input = json!({"changes": changes.iter().map(|c| json!({"path": c.path, "kind": c.kind, "diff": c.diff}))
        .collect::<Vec<_>>()});
    let kind = if !changes.is_empty() && changes.iter().all(|c| c.kind() == "delete") {
        ToolKind::Delete
    } else {
        ToolKind::Edit
    };
    let title = match changes {
        [one] => one.path.clone(),
        many => many.iter().map(|c| c.path.as_str()).collect::<Vec<_>>().join(", "),
    };
    let view = match changes {
        [one] if one.kind() == "add" => ToolView::Write {
            path: one.path.clone(),
            content: one.diff.clone(),
        },
        [one] => ToolView::Edit {
            path: one.path.clone(),
            edits: Vec::new(),
        },
        _ => ToolView::Other,
    };
    let name = if changes.iter().all(|c| c.kind() == "add") {
        "Write"
    } else {
        "Edit"
    };
    let mut card = Card::new(name, kind, title, input, view, state);
    card.output = match changes {
        [] => None,
        [one] => Some(ToolOutput::Diff {
            path: one.path.clone(),
            hunks: match one.kind() {
                "add" => diff::whole(&one.diff, false),
                "delete" => diff::whole(&one.diff, true),
                _ => diff::unified(&one.diff),
            },
        }),
        many => Some(ToolOutput::Text(
            many.iter()
                .map(|c| format!("{}\n{}", c.path, c.diff))
                .collect::<Vec<_>>()
                .join("\n"),
        )),
    };
    card
}

/// The text of MCP or dynamic tool content: its text parts, one per line.
fn content_text(content: &[ContentPart]) -> Option<String> {
    let parts: Vec<&str> = content.iter().filter_map(|c| c.text.as_deref()).collect();
    (!parts.is_empty()).then(|| parts.join("\n"))
}

/// The pictures of MCP or dynamic tool content: an MCP tool sends the bytes, a dynamic one a data URI.
fn content_pictures(content: &[ContentPart]) -> Vec<Picture> {
    content
        .iter()
        .filter_map(|part| {
            let uri = part.image_url.as_deref().and_then(|uri| uri.split_once(";base64,"));
            Picture::decoded(part.data.as_deref().or(uri.map(|(_, data)| data))?)
        })
        .collect()
}

/// The card of a picture Codex generated, which it sends along or only leaves in a file.
fn image_generation(item: &Item) -> Option<Card> {
    let Item::ImageGeneration {
        status,
        revised_prompt,
        result,
        saved_path,
        failure,
        ..
    } = item
    else {
        return None;
    };
    let name = "imageGeneration";
    let title = revised_prompt.clone().unwrap_or_else(|| name.to_owned());
    let status = if failure.is_some() { "failed" } else { status };
    let input = json!({"prompt": revised_prompt});
    let mut card = Card::new(name, ToolKind::Other, title, input, ToolView::Other, status);
    let said = failure.as_ref().map(|failure| failure.kind.clone());
    card.output = said.or_else(|| saved_path.clone()).map(ToolOutput::Text);
    let sent = result.as_deref().and_then(Picture::decoded);
    let picture = sent.or_else(|| Picture::read(saved_path.as_deref()?.as_ref()));
    card.pictures = picture.into_iter().collect();
    Some(card)
}

fn mcp(item: &Item) -> Option<Card> {
    let Item::McpToolCall {
        server,
        tool,
        arguments,
        status,
        result,
        error,
        duration_ms,
        ..
    } = item
    else {
        return None;
    };
    let view = ToolView::Mcp {
        server: server.clone(),
        tool: tool.clone(),
    };
    let mut card = Card::new(tool, ToolKind::Mcp, tool.clone(), arguments.clone(), view, status);
    let result_text = result
        .as_ref()
        .and_then(|r| r.content.as_deref())
        .and_then(content_text);
    let error_text = error.as_ref().and_then(|e| e.message.clone());
    card.output = error_text.or(result_text).map(ToolOutput::Text);
    card.pictures = (result.as_ref().and_then(|r| r.content.as_deref())).map_or_else(Vec::new, content_pictures);
    card.elapsed = duration_ms.map(Duration::from_millis);
    Some(card)
}

fn web_search(query: &str, action: Option<&Value>) -> Card {
    let url = action
        .filter(|a| text(a, "type") == Some("openPage"))
        .and_then(|a| text(a, "url"));
    let (title, view) = match url {
        Some(url) => (
            url.to_string(),
            ToolView::Fetch {
                url: url.to_string(),
                prompt: None,
            },
        ),
        None => (
            query.to_string(),
            ToolView::WebSearch {
                query: query.to_string(),
            },
        ),
    };
    let input = json!({"query": query, "action": action});
    Card::new("WebSearch", ToolKind::Fetch, title, input, view, "inProgress")
}

/// The card of a tool item; `None` for items that are no tool.
pub(crate) fn card(item: &Item) -> Option<Card> {
    let mut card = tool_card(item)?;
    card.id = item.id().unwrap_or_default().to_string();
    Some(card)
}

fn tool_card(item: &Item) -> Option<Card> {
    Some(match item {
        Item::CommandExecution {
            command: line,
            cwd,
            command_actions,
            status,
            aggregated_output,
            duration_ms,
            ..
        } => command(
            line,
            cwd,
            command_actions,
            status,
            aggregated_output.as_ref(),
            *duration_ms,
        ),
        Item::FileChange { changes, status, .. } => file_change(changes, status),
        Item::McpToolCall { .. } => mcp(item)?,
        Item::DynamicToolCall {
            tool,
            arguments,
            status,
            content_items,
            duration_ms,
            ..
        } => {
            let mut card = Card::new(
                tool,
                ToolKind::Other,
                tool.clone(),
                arguments.clone(),
                ToolView::Other,
                status,
            );
            card.output = content_items.as_deref().and_then(content_text).map(ToolOutput::Text);
            card.pictures = content_items.as_deref().map_or_else(Vec::new, content_pictures);
            card.elapsed = duration_ms.map(Duration::from_millis);
            card
        }
        Item::CollabAgentToolCall {
            tool, prompt, status, ..
        } => {
            let prompt = prompt.clone().unwrap_or_default();
            Card::new(
                tool,
                ToolKind::Think,
                tool.clone(),
                json!({"prompt": prompt}),
                ToolView::Other,
                status,
            )
        }
        Item::WebSearch { query, action, .. } => web_search(query, action.as_ref()),
        Item::ImageGeneration { .. } => image_generation(item)?,
        Item::ImageView { path, .. } => {
            let view = ToolView::Read {
                path: path.clone(),
                offset: None,
                limit: None,
            };
            let mut card = Card::new(
                "imageView",
                ToolKind::Read,
                path.clone(),
                json!({"path": path}),
                view,
                "completed",
            );
            card.pictures = Picture::read(path.as_ref()).into_iter().collect();
            card
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(value: Value) -> Item {
        Item::read(&value).unwrap()
    }

    #[test]
    fn a_command_shows_without_the_shell_that_runs_it() {
        for (line, shown) in [
            (
                r#"/bin/zsh -lc "sleep 25; echo \"fertig mit 'Pause'\"""#,
                r#"sleep 25; echo "fertig mit 'Pause'""#,
            ),
            (r#"bash -lc 'echo '"'"'a b'"'"''"#, "echo 'a b'"),
            (r#"/bin/zsh -lc "printf '%s\n' \$HOME""#, r"printf '%s\n' $HOME"),
            ("/bin/zsh -lc ls", "ls"),
            ("/bin/zsh -lc 'ls' x", "/bin/zsh -lc 'ls' x"),
            ("ssh host -lc 'ls'", "ssh host -lc 'ls'"),
            ("ls -la", "ls -la"),
        ] {
            assert_eq!(super::without_shell(line), shown);
        }
    }

    #[test]
    fn a_command_that_only_reads_or_searches_gets_that_card() {
        let item = read(
            json!({"type": "commandExecution", "id": "c", "command": "cat a.rs", "cwd": "/w",
            "commandActions": [{"type": "read", "command": "cat a.rs", "name": "a.rs", "path": "/w/a.rs"}],
            "status": "completed", "aggregatedOutput": "fn main() {}", "exitCode": 0, "durationMs": 12}),
        );
        let shown = card(&item).unwrap();
        assert_eq!(shown.kind, ToolKind::Read);
        assert!(matches!(&shown.view, ToolView::Read { path, .. } if path == "/w/a.rs"));
        assert_eq!(shown.elapsed, Some(Duration::from_millis(12)));
        let item = read(
            json!({"type": "commandExecution", "id": "c", "command": "cargo test", "cwd": "/w",
            "commandActions": [{"type": "unknown", "command": "cargo test"}], "status": "declined"}),
        );
        let shown = card(&item).unwrap();
        assert_eq!((shown.kind, shown.status), (ToolKind::Execute, ToolStatus::Failed));
    }

    #[test]
    fn a_new_file_is_a_write_and_an_update_a_diff() {
        let add = FileChange {
            path: "new.txt".into(),
            kind: json!({"type": "add"}),
            diff: "hello\n".into(),
        };
        let card = file_change(std::slice::from_ref(&add), "inProgress");
        assert!(matches!(&card.view, ToolView::Write { content, .. } if content == "hello\n"));
        let update = FileChange {
            path: "a.txt".into(),
            kind: json!({"type": "update", "move_path": null}),
            diff: "@@ -1 +1 @@\n-a\n+b\n".into(),
        };
        let card = file_change(std::slice::from_ref(&update), "completed");
        let Some(ToolOutput::Diff { hunks, .. }) = &card.output else {
            panic!("{card:?}")
        };
        assert_eq!(hunks[0].lines, ["-a", "+b"]);
        let card = file_change(&[add, update], "completed");
        assert_eq!(card.title, "new.txt, a.txt");
        assert!(matches!(card.output, Some(ToolOutput::Text(_))));
    }

    #[test]
    fn an_mcp_call_shows_its_text_or_its_error() {
        let item = read(
            json!({"type": "mcpToolCall", "id": "m", "server": "docs", "tool": "search",
            "arguments": {"q": "x"}, "status": "completed",
            "result": {"content": [{"type": "text", "text": "found"}]}}),
        );
        let shown = card(&item).unwrap();
        assert_eq!(shown.output, Some(ToolOutput::Text("found".into())));
        let item = read(
            json!({"type": "mcpToolCall", "id": "m", "server": "docs", "tool": "search",
            "arguments": {}, "status": "failed", "error": {"message": "offline"}}),
        );
        assert_eq!(card(&item).unwrap().output, Some(ToolOutput::Text("offline".into())));
    }

    #[test]
    fn tools_show_the_pictures_they_returned() {
        let count = |item: Value| {
            let card = card(&serde_json::from_value(item).unwrap()).unwrap();
            card.pictures.len()
        };
        let mcp = json!({"type": "mcpToolCall", "id": "i", "server": "s", "tool": "shot", "status": "completed",
            "result": {"content": [{"type": "text", "text": "done"},
                {"type": "image", "data": "iVBORw0K", "mimeType": "image/png"},
                {"type": "audio", "data": "UklGRg==", "mimeType": "audio/wav"}]}});
        assert_eq!(count(mcp), 1);
        let dynamic = json!({"type": "dynamicToolCall", "id": "i", "tool": "shot", "status": "completed",
            "contentItems": [{"type": "inputImage", "imageUrl": "data:image/png;base64,iVBORw0K"},
                {"type": "inputImage", "imageUrl": "https://example.com/a.png"}]});
        assert_eq!(count(dynamic), 1);
        let file = std::env::temp_dir().join(format!("codex-picture-{}.png", std::process::id()));
        std::fs::write(&file, b"\x89PNG\r\n").unwrap();
        assert_eq!(count(json!({"type": "imageView", "id": "i", "path": file})), 1);
        let drawn = |more: Value| {
            let mut item =
                json!({"type": "imageGeneration", "id": "i", "status": "completed", "revisedPrompt": "a cat"});
            item.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            item
        };
        assert_eq!(count(drawn(json!({"result": "iVBORw0K", "failure": null}))), 1);
        assert_eq!(count(drawn(json!({"fileId": "f", "savedPath": file}))), 1);
        let refused = drawn(json!({"result": "", "failure": {"type": "usageLimitExceeded", "limitId": "l"}}));
        let refused = card(&read(refused)).unwrap();
        assert_eq!((refused.status, refused.pictures.len()), (ToolStatus::Failed, 0));
        assert_eq!(refused.output, Some(ToolOutput::Text("usageLimitExceeded".into())));
        std::fs::remove_file(&file).unwrap();
        assert_eq!(count(json!({"type": "imageView", "id": "i", "path": file})), 0);
    }
}
