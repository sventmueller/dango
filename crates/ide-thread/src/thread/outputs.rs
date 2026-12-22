//! How the outputs of commands and background items grow.

use crate::model::OutputTail;
use crate::{STREAMED_OUTPUT, Text, ToolOutput};

/// Puts what `next` knows into `known`, whose fields `next` leaves `None` stay; whether that changed it.
pub(super) fn patch_tail(known: &mut OutputTail, next: OutputTail) -> bool {
    let mut changed = false;
    if next.path.is_some() && next.path != known.path {
        known.path = next.path;
        changed = true;
    }
    if let Some(text) = next.text
        && (known.text.as_ref() != Some(&text) || known.truncated != next.truncated)
    {
        known.text = Some(text);
        known.truncated = next.truncated;
        changed = true;
    }
    if next.total_bytes.is_some() && next.total_bytes != known.total_bytes {
        known.total_bytes = next.total_bytes;
        changed = true;
    }
    changed
}

/// Adds `text` to the end of `tail`, keeping its last [`STREAMED_OUTPUT`] bytes.
pub(super) fn append_tail(tail: &mut OutputTail, text: &str) {
    tail.total_bytes = Some(tail.total_bytes.unwrap_or_default().saturating_add(text.len() as u64));
    let output = tail.text.get_or_insert_with(Text::new);
    output.push(text);
    if output.keep_last(STREAMED_OUTPUT) {
        tail.truncated = true;
    }
}

/// Adds `text` to the end of what a command wrote, keeping its last [`STREAMED_OUTPUT`] bytes; whether that
/// changed the output.
pub(super) fn append_output(output: &mut Option<ToolOutput>, text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    match output {
        Some(ToolOutput::Terminal { stdout, .. }) => {
            stdout.push(text);
            stdout.keep_last(STREAMED_OUTPUT);
        }
        Some(ToolOutput::Text(known)) => {
            let mut stdout = Text::from(std::mem::take(known));
            stdout.push(text);
            stdout.keep_last(STREAMED_OUTPUT);
            *output = Some(ToolOutput::Terminal {
                stdout,
                stderr: String::new(),
                interrupted: false,
            });
        }
        Some(ToolOutput::Diff { .. } | ToolOutput::Unknown(_)) => return false,
        None => {
            *output = Some(ToolOutput::Terminal {
                stdout: text.into(),
                stderr: String::new(),
                interrupted: false,
            });
        }
    }
    true
}

/// Puts what `known` knows into the fields `next` leaves `None`.
pub(super) fn merge_tail(next: &mut OutputTail, known: &OutputTail) {
    if next.path.is_none() {
        next.path.clone_from(&known.path);
    }
    if next.text.is_none() {
        next.text.clone_from(&known.text);
        next.truncated = known.truncated;
    }
    if next.total_bytes.is_none() {
        next.total_bytes = known.total_bytes;
    }
}
