//! OpenCode's tools as cards. The names and inputs are those of OpenCode 2.2.6's built-in tools, which the schema does
//! not describe (a tool's input is any object there): `shell`, `read`, `write`, `edit`, `patch`, `glob`, `grep`,
//! `webfetch`, `websearch`, `subagent`, `todowrite`, `question` and `skill`, with the 1.x names `bash`, `task` and
//! `apply_patch` read the same. Any other tool, such as an MCP server's, keeps its own name.

use std::time::Duration;

use ide_agent_core::json::read;
use ide_thread::{Picture, TextEdit, Todo, TodoStatus, ToolKind, ToolOutput, ToolView};
use serde_json::Value;

use super::payload::{ContentPart, ToolInput, ToolMetadata};
use ide_agent_core::diff;

/// What a card shows of a tool's input.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Card {
    pub(crate) name: String,
    pub(crate) kind: ToolKind,
    pub(crate) title: String,
    pub(crate) view: ToolView,
}

/// The first of `fields` that is there.
fn first<'a>(fields: &[&'a Option<String>]) -> Option<&'a str> {
    fields.iter().find_map(|f| f.as_deref())
}

fn string(field: &Option<String>) -> String {
    field.clone().unwrap_or_default()
}

/// The files a patch in OpenCode's format adds, updates or deletes.
fn patched_files(patch: &str) -> Vec<&str> {
    patch
        .lines()
        .filter_map(|line| {
            ["*** Add File: ", "*** Update File: ", "*** Delete File: "]
                .iter()
                .find_map(|prefix| line.strip_prefix(prefix))
        })
        .map(str::trim)
        .collect()
}

fn card(name: &str, kind: ToolKind, title: String, view: ToolView) -> Card {
    Card {
        name: name.to_string(),
        kind,
        title,
        view,
    }
}

fn command(input: &ToolInput) -> Card {
    let line = string(&input.command);
    let view = ToolView::Command {
        command: line.clone(),
        description: input.description.clone(),
        background: input.background,
        timeout: input.timeout.filter(|ms| *ms > 0).map(Duration::from_millis),
    };
    // Named as Claude Code names its tools, so the cards read the same for every agent.
    card("Bash", ToolKind::Execute, line, view)
}

fn path(input: &ToolInput) -> String {
    first(&[&input.path, &input.file_path]).unwrap_or_default().to_string()
}

fn file_tool(tool: &str, input: &ToolInput) -> Card {
    let path = path(input);
    match tool {
        "read" => {
            let view = ToolView::Read {
                path: path.clone(),
                offset: input.offset,
                limit: input.limit,
            };
            card("Read", ToolKind::Read, path, view)
        }
        "write" => {
            let view = ToolView::Write {
                path: path.clone(),
                content: string(&input.content),
            };
            card("Write", ToolKind::Edit, path, view)
        }
        _ => {
            let edits = vec![TextEdit {
                old: string(&input.old_string),
                new: string(&input.new_string),
                replace_all: input.replace_all,
            }];
            let view = ToolView::Edit {
                path: path.clone(),
                edits,
            };
            card("Edit", ToolKind::Edit, path, view)
        }
    }
}

fn search(tool: &str, input: &ToolInput) -> Card {
    let pattern = string(&input.pattern);
    let path = input.path.clone();
    if tool == "glob" {
        let view = ToolView::Search {
            pattern: String::new(),
            path,
            glob: Some(pattern.clone()),
            results: None,
        };
        return card("Glob", ToolKind::Search, pattern, view);
    }
    let view = ToolView::Search {
        pattern: pattern.clone(),
        path,
        glob: input.include.clone(),
        results: None,
    };
    card("Grep", ToolKind::Search, pattern, view)
}

fn subagent(input: &ToolInput) -> Card {
    let prompt = string(&input.prompt);
    let description = input
        .description
        .clone()
        .unwrap_or_else(|| ide_thread::title_from(&prompt));
    let view = ToolView::Agent {
        description: description.clone(),
        agent_type: first(&[&input.agent, &input.subagent_type]).map(str::to_string),
        prompt,
        background: false,
    };
    card("Task", ToolKind::Think, description, view)
}

/// The card of the tool `tool` with `input`, which may still be empty while the model writes it.
pub(crate) fn card_for(tool: &str, input: &Value) -> Card {
    let input: ToolInput = read(input);
    let input = &input;
    match tool {
        "shell" | "bash" => command(input),
        "read" | "write" | "edit" => file_tool(tool, input),
        "patch" | "apply_patch" => {
            let files = patched_files(input.patch_text.as_deref().unwrap_or_default());
            let title = if files.is_empty() {
                "patch".to_string()
            } else {
                files.join(", ")
            };
            card("Edit", ToolKind::Edit, title, ToolView::Other)
        }
        "glob" | "grep" => search(tool, input),
        "webfetch" => {
            let url = string(&input.url);
            let view = ToolView::Fetch {
                url: url.clone(),
                prompt: None,
            };
            card("WebFetch", ToolKind::Fetch, url, view)
        }
        "websearch" => {
            let query = string(&input.query);
            let view = ToolView::WebSearch { query: query.clone() };
            card("WebSearch", ToolKind::Fetch, query, view)
        }
        "subagent" | "task" => subagent(input),
        "todowrite" => card("TodoWrite", ToolKind::Other, "todowrite".into(), ToolView::Other),
        "question" => card("AskUserQuestion", ToolKind::Other, "question".into(), ToolView::Other),
        "skill" => {
            let id = first(&[&input.id, &input.name]).unwrap_or_default().to_string();
            card("Skill", ToolKind::Other, id, ToolView::Other)
        }
        other => card(other, ToolKind::Other, other.to_string(), ToolView::Other),
    }
}

/// The text parts of a tool's `content`, one per line.
pub(crate) fn content_text(content: &[ContentPart]) -> Option<String> {
    let parts: Vec<&str> = content
        .iter()
        .filter(|c| c.kind.as_deref() == Some("text"))
        .filter_map(|c| c.text.as_deref())
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n"))
}

/// The pictures among the files of a tool's `content`, which carry their bytes in the URI.
pub(crate) fn pictures(content: &[ContentPart]) -> Vec<Picture> {
    (content.iter().filter_map(|part| part.uri.as_deref()))
        .filter_map(|uri| uri.strip_prefix("data:")?.split_once(";base64,"))
        .filter_map(|(_, data)| Picture::decoded(data))
        .collect()
}

/// The one changed file of an edit's metadata as a diff, from its `files` of `FileDiff.Info`.
fn file_diff(metadata: &ToolMetadata) -> Option<ToolOutput> {
    let [one] = &**metadata.files.as_ref()? else {
        return None;
    };
    let path = one.file.clone()?;
    let hunks = diff::unified(one.patch.as_deref()?);
    (!hunks.is_empty()).then_some(ToolOutput::Diff { path, hunks })
}

/// What a settled tool returned: a command's output as a terminal's, a file change as its diff, else its text.
pub(crate) fn output(
    tool: &str,
    input: &Value,
    content: &[ContentPart],
    metadata: &ToolMetadata,
) -> Option<ToolOutput> {
    let text = content_text(content);
    match tool {
        "shell" | "bash" => Some(ToolOutput::Terminal {
            stdout: text.unwrap_or_default().into(),
            stderr: String::new(),
            interrupted: false,
        }),
        "edit" | "patch" | "apply_patch" => file_diff(metadata).or(text.map(ToolOutput::Text)),
        "write" => {
            let input: ToolInput = read(input);
            let path = path(&input);
            let hunks = diff::whole(input.content.as_deref().unwrap_or_default(), false);
            if hunks.is_empty() {
                text.map(ToolOutput::Text)
            } else {
                Some(ToolOutput::Diff { path, hunks })
            }
        }
        _ => text.map(ToolOutput::Text),
    }
}

/// The to-do list a `todowrite` call sets; a cancelled item counts as done.
pub(crate) fn todos(input: &Value) -> Option<Vec<Todo>> {
    let items = read::<ToolInput>(input).todos?;
    Some(
        items
            .0
            .into_iter()
            .filter_map(|item| {
                Some(Todo {
                    content: item.content?,
                    active_form: None,
                    status: match item.status.as_deref() {
                        Some("in_progress") => TodoStatus::InProgress,
                        Some("completed" | "cancelled") => TodoStatus::Completed,
                        _ => TodoStatus::Pending,
                    },
                })
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use ide_agent_core::json::List;
    use serde::Deserialize;
    use serde_json::json;

    use super::*;

    #[test]
    fn built_in_tools_get_the_names_and_views_claude_code_uses() {
        let shell = card_for(
            "shell",
            &json!({"command": "ls -la", "description": "List", "timeout": 5000}),
        );
        assert_eq!((shell.name.as_str(), shell.kind), ("Bash", ToolKind::Execute));
        assert!(matches!(&shell.view, ToolView::Command { timeout: Some(t), .. } if *t == Duration::from_secs(5)));
        let edit = card_for("edit", &json!({"path": "a.txt", "oldString": "two", "newString": "2"}));
        assert!(matches!(&edit.view, ToolView::Edit { edits, .. } if edits[0].new == "2"));
        let read = card_for("read", &json!({"path": "src/a.rs", "offset": 10, "limit": 5}));
        assert_eq!(read.view.line_range(), Some((10, Some(14))));
        let grep = card_for("grep", &json!({"pattern": "fn main", "include": "*.rs"}));
        assert!(matches!(&grep.view, ToolView::Search { glob: Some(g), .. } if g == "*.rs"));
        let glob = card_for("glob", &json!({"pattern": "**/*.rs"}));
        assert_eq!((glob.name.as_str(), glob.title.as_str()), ("Glob", "**/*.rs"));
        let patch = card_for(
            "patch",
            &json!({"patchText": "*** Begin Patch\n*** Update File: a.rs\n*** Add File: b.rs\n"}),
        );
        assert_eq!(patch.title, "a.rs, b.rs");
        let task = card_for(
            "subagent",
            &json!({"agent": "general", "description": "Find it", "prompt": "Look"}),
        );
        assert!(matches!(&task.view, ToolView::Agent { agent_type: Some(a), .. } if a == "general"));
        assert_eq!(card_for("bash", &json!({"command": "pwd"})).name, "Bash");
        assert_eq!(card_for("docs_search", &json!({})).name, "docs_search");
        assert_eq!(
            card_for("websearch", &json!({"query": "q"})).view,
            ToolView::WebSearch { query: "q".into() }
        );
    }

    #[test]
    fn outputs_follow_the_tool() {
        let parts = json!([{"type": "text", "text": "a.txt"}, {"type": "file", "uri": "x", "mime": "y"}]);
        let content = List::<ContentPart>::deserialize(&parts).unwrap().0;
        let none = ToolMetadata::default();
        assert!(matches!(output("shell", &json!({}), &content, &none),
            Some(ToolOutput::Terminal { stdout, .. }) if stdout == "a.txt"));
        let metadata: ToolMetadata = read(&json!({"files": [{"file": "a.txt",
            "patch": "@@ -1,2 +1,2 @@\n one\n-two\n+2\n", "additions": 1, "deletions": 1, "status": "modified"}]}));
        let Some(ToolOutput::Diff { path, hunks }) = output("edit", &json!({}), &content, &metadata) else {
            panic!()
        };
        assert_eq!((path.as_str(), hunks[0].lines.len()), ("a.txt", 3));
        assert_eq!(
            output("edit", &json!({}), &content, &none),
            Some(ToolOutput::Text("a.txt".into()))
        );
        let two: ToolMetadata = read(&json!({"files": [{"file": "a", "patch": "p"}, {"file": "b", "patch": "p"}]}));
        assert_eq!(output("edit", &json!({}), &[], &two), None);
        let written = output("write", &json!({"path": "n.txt", "content": "x\ny\n"}), &[], &none);
        assert!(matches!(written, Some(ToolOutput::Diff { hunks, .. }) if hunks[0].lines == ["+x", "+y"]));
        assert_eq!(output("read", &json!({}), &[], &none), None);
    }

    #[test]
    fn inputs_of_another_type_read_as_missing() {
        let card = card_for(
            "read",
            &json!({"path": 3, "filePath": "b.rs", "offset": "10", "limit": 5}),
        );
        assert_eq!(
            card.view,
            ToolView::Read {
                path: "b.rs".into(),
                offset: None,
                limit: Some(5)
            }
        );
        let shell = card_for("shell", &json!({"command": "ls", "background": "yes", "timeout": 0}));
        assert!(matches!(
            &shell.view,
            ToolView::Command {
                background: false,
                timeout: None,
                ..
            }
        ));
        assert_eq!(card_for("skill", &json!({"id": null, "name": "s"})).title, "s");
        assert_eq!(card_for("shell", &json!(["ls"])).title, "");
        assert_eq!(todos(&json!({"todos": "x"})), None);
        assert_eq!(
            todos(&json!({"todos": ["x", {"content": "a"}]})).map(|l| l.len()),
            Some(1)
        );
    }

    #[test]
    fn todos_read_with_their_states() {
        let list = todos(&json!({"todos": [{"content": "a", "status": "in_progress"},
            {"content": "b", "status": "cancelled"}, {"content": "c", "status": "pending"}, {"status": "x"}]}))
        .unwrap();
        let states: Vec<TodoStatus> = list.iter().map(|t| t.status.clone()).collect();
        assert_eq!(
            states,
            [TodoStatus::InProgress, TodoStatus::Completed, TodoStatus::Pending]
        );
        assert_eq!(todos(&json!({})), None);
    }

    #[test]
    fn files_that_are_pictures_show_as_such() {
        let content: Vec<ContentPart> = serde_json::from_value(json!([
            {"type": "text", "text": "read"},
            {"type": "file", "uri": "data:image/png;base64,iVBORw0K", "mime": "image/png"},
            {"type": "file", "uri": "data:application/pdf;base64,JVBERi0=", "mime": "application/pdf"},
            {"type": "file", "uri": "file:///a.png", "mime": "image/png"},
        ]))
        .unwrap();
        assert_eq!(pictures(&content).len(), 1);
    }
}
