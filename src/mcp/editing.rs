//! What the user has open in the editor, for an agent they speak to about it.

use std::path::Path;

use ide_mcp::reading::foreign;
use ide_ui_common::workspace_host::Workspace;

use super::errands::{Call, Job, named};
use crate::window::AppContext;

/// The most files an answer lists.
const FILES: usize = 100;
/// The most characters of the selection an answer holds.
const SELECTION: usize = 20_000;

/// A file open in an editor.
struct Open {
    /// `None` for a text that was never saved.
    name: Option<String>,
    is_unsaved: bool,
}

/// The editor in front.
struct Front {
    name: Option<String>,
    line: u32,
    column: u32,
    selection: Option<String>,
}

pub(super) fn state(cx: &AppContext, call: Call, job: &Job) {
    let Some(workspace) = Workspace::open(job.who.workspace) else {
        return call.fail("The window of the project was closed meanwhile.");
    };
    let name = |path: Option<&Path>| path.map(|path| named(job, path));
    let open: Vec<Open> = ide_ui_editor::editors_in(cx.editor(), &workspace)
        .iter()
        .map(|view| Open {
            name: name(view.document().path()),
            is_unsaved: view.document().is_dirty(),
        })
        .collect();
    let front = ide_ui_editor::focused_editor(cx.editor(), &workspace).map(|view| {
        let caret = ide_ui_editor::caret(&view);
        Front {
            name: name(caret.path.as_deref()),
            line: caret.line,
            column: caret.column,
            selection: caret.selection,
        }
    });
    call.done(foreign("the editor", &told(&open, front.as_ref())));
}

fn told(open: &[Open], front: Option<&Front>) -> String {
    let title = |name: &Option<String>| name.clone().unwrap_or_else(|| "a text without a file".to_owned());
    if open.is_empty() {
        return "The user has no file open in the editor.".to_owned();
    }
    let mut lines = vec!["Open files:".to_owned()];
    lines.extend(open.iter().take(FILES).map(|file| {
        let unsaved = if file.is_unsaved { " (unsaved changes)" } else { "" };
        format!("{}{unsaved}", title(&file.name))
    }));
    if open.len() > FILES {
        lines.push(format!("… and {} more", open.len() - FILES));
    }
    let Some(front) = front else {
        lines.push("None of them is in front.".to_owned());
        return lines.join("\n");
    };
    lines.push(format!(
        "\nIn front: {}, caret at line {}, column {}",
        title(&front.name),
        front.line,
        front.column
    ));
    lines.push(match &front.selection {
        Some(text) => match text.char_indices().nth(SELECTION) {
            Some((end, _)) => format!("The start of the selected text:\n{}…", &text[..end]),
            None => format!("Selected text:\n{text}"),
        },
        None => "Nothing is selected.".to_owned(),
    });
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn front(selection: Option<String>) -> Front {
        Front {
            name: Some("src/a.rs".into()),
            line: 7,
            column: 3,
            selection,
        }
    }

    #[test]
    fn the_open_files_are_told_with_the_one_in_front() {
        let open = [
            Open {
                name: Some("src/a.rs".into()),
                is_unsaved: true,
            },
            Open {
                name: None,
                is_unsaved: false,
            },
        ];
        let text = told(&open, Some(&front(Some("let x".into()))));
        assert_eq!(
            text,
            "Open files:\nsrc/a.rs (unsaved changes)\na text without a file\n\nIn front: src/a.rs, caret at line 7, column 3\nSelected text:\nlet x"
        );
        assert!(told(&open, None).ends_with("None of them is in front."));
        assert!(told(&[], None).contains("no file open"));
    }

    #[test]
    fn a_long_selection_is_cut_on_a_character() {
        let open = [Open {
            name: None,
            is_unsaved: false,
        }];
        let text = told(&open, Some(&front(Some("ä".repeat(SELECTION + 1)))));
        assert!(text.ends_with("ä…"));
        assert_eq!(text.matches('ä').count(), SELECTION);
    }
}
