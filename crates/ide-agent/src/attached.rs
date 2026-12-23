//! The user's message as the model reads it, with the files and selections attached to it.

use std::path::Path;

use ide_thread::{Attachment, UserMessage};

use crate::workspace::Workspace;

/// Characters of an attached file the model gets at most.
const MAX_FILE: usize = 100_000;

/// The text of `message` with what is attached to it as text, and the files among it that could not be read, as the
/// user knows them; the model learns of those as well.
pub(crate) fn with_attachments(message: &UserMessage, workspace: &Workspace) -> (String, Vec<String>) {
    let mut text = message.text.clone();
    let mut unread = Vec::new();
    for attachment in &message.attachments {
        match attachment {
            Attachment::File { path, lines } => {
                let shown = workspace.display(path);
                let content = file(path, *lines).unwrap_or_else(|error| {
                    unread.push(shown.clone());
                    format!("The app could not read this attached file as text: {error}")
                });
                text.push_str(&format!("\n\n<file path=\"{shown}\">\n{content}\n</file>"));
            }
            Attachment::Selection {
                path,
                lines,
                text: selected,
            } => {
                text.push_str(&format!(
                    "\n\n<selection path=\"{}\" lines=\"{}-{}\">\n{selected}\n</selection>",
                    workspace.display(path),
                    lines.0,
                    lines.1
                ));
            }
            Attachment::External {
                source, text: outside, ..
            } => {
                text.push_str("\n\n");
                text.push_str(&ide_thread::external_text(source, outside));
            }
            Attachment::Image { .. } | Attachment::Unknown(_) => {}
        }
    }
    (text, unread)
}

/// The text of the file at `path`, or of its `lines` counted from 1.
fn file(path: &Path, lines: Option<(u32, u32)>) -> std::io::Result<String> {
    let content = std::fs::read_to_string(path)?;
    Ok(match lines {
        Some((first, last)) => content
            .lines()
            .skip(usize::try_from(first.saturating_sub(1)).unwrap_or(0))
            .take(usize::try_from(last.saturating_sub(first) + 1).unwrap_or(0))
            .collect::<Vec<_>>()
            .join("\n"),
        None => content.chars().take(MAX_FILE).collect(),
    })
}
