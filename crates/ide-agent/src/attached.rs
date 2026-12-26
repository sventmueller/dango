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
        None => whole(content),
    })
}

/// `content`, or its beginning with a word on what is missing where it is longer than the model gets.
fn whole(content: String) -> String {
    let Some((end, _)) = content.char_indices().nth(MAX_FILE) else {
        return content;
    };
    let shown = &content[..end];
    format!(
        "{shown}\n(the file goes on: these are the first {MAX_FILE} of its {} characters; read on with read_file from \
         offset {})",
        content.chars().count(),
        shown.matches('\n').count() + 1
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_longer_than_the_model_gets_says_where_it_goes_on() {
        let dir = ide_core::testing::scratch("agent-attached");
        let path = dir.join("long.txt");
        std::fs::write(&path, "é".repeat(MAX_FILE)).unwrap();
        assert_eq!(file(&path, None).unwrap(), "é".repeat(MAX_FILE), "all of it");
        std::fs::write(&path, "line\n".repeat(MAX_FILE / 5 + 10)).unwrap();
        let cut = file(&path, None).unwrap();
        assert!(
            cut.ends_with("first 100000 of its 100050 characters; read on with read_file from offset 20001)"),
            "{}",
            &cut[MAX_FILE..]
        );
    }
}
