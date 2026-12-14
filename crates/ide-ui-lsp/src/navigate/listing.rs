//! The rows of the sheet of locations, prepared off the main thread: the locations in order, each with the text of
//! its line, every file read at most once and let go of before the next (E314).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ide_document::Text;
use ide_lsp::lsp_types::{Location, Range as LspRange};

/// How many characters of its line a row shows.
const EXCERPT: usize = 140;

pub(super) struct Entry {
    pub(super) path: PathBuf,
    pub(super) range: LspRange,
    pub(super) title: String,
}

/// The texts of the open editors by their file, shared with the editors rather than copied.
pub(super) type Open = HashMap<PathBuf, Text>;

/// The rows of the sheet for `locations`, by file, line and column, each with its line's text: from `open` for a
/// file an editor shows, else from the file when `read` allows it, so only off the main thread.
pub(super) fn entries(root: &Path, mut locations: Vec<Location>, open: &Open, read: bool) -> Vec<Entry> {
    sort(&mut locations);
    let mut rows = Vec::with_capacity(locations.len());
    for group in locations.chunk_by(|a, b| a.uri.as_str() == b.uri.as_str()) {
        let Some(path) = group.first().and_then(|l| ide_lsp::uri::to_path(&l.uri)) else {
            continue;
        };
        let shown = path.strip_prefix(root).unwrap_or(&path).display().to_string();
        let mut lines: Vec<u32> = group.iter().map(|l| l.range.start.line).collect();
        lines.dedup();
        let excerpts = excerpts(&path, &lines, open, read);
        for location in group {
            let line = location.range.start.line;
            let excerpt = lines
                .binary_search(&line)
                .ok()
                .and_then(|i| excerpts.get(i))
                .map_or("", String::as_str);
            rows.push(Entry {
                path: path.clone(),
                range: location.range,
                title: format!("{shown}:{}   {excerpt}", line + 1),
            });
        }
    }
    rows
}

/// Orders `locations` by file, line and column.
fn sort(locations: &mut [Location]) {
    fn key(location: &Location) -> (&str, u32, u32) {
        let start = location.range.start;
        (location.uri.as_str(), start.line, start.character)
    }
    locations.sort_by(|a, b| key(a).cmp(&key(b)));
}

/// The texts of the ascending `lines` of `path`, as many as the file has of them.
fn excerpts(path: &Path, lines: &[u32], open: &Open, read: bool) -> Vec<String> {
    if let Some(text) = open.get(path) {
        return lines
            .iter()
            .map(|&line| {
                text.line(usize::try_from(line).unwrap_or(usize::MAX))
                    .map(|l| excerpt(l.chars()))
                    .unwrap_or_default()
            })
            .collect();
    }
    if !read {
        return Vec::new();
    }
    std::fs::read_to_string(path).map_or_else(|_| Vec::new(), |text| excerpts_in(&text, lines))
}

/// The texts of the ascending `lines` of `text`, found in one pass, as many as it has of them.
fn excerpts_in(text: &str, lines: &[u32]) -> Vec<String> {
    let mut found = Vec::with_capacity(lines.len());
    let mut wanted = lines.iter().copied().peekable();
    for (number, line) in (0u32..).zip(split_lines(text)) {
        let Some(next) = wanted.peek().copied() else {
            break;
        };
        if next == number {
            found.push(excerpt(line.chars()));
            wanted.next();
        }
    }
    found
}

/// The lines of `text` without their breaks, which are LF, CRLF and a lone CR, as a language server counts them
/// and as `Text` does.
fn split_lines(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let left = rest?;
        let Some(at) = left.find(['\n', '\r']) else {
            rest = None;
            return Some(left);
        };
        let after = if left[at..].starts_with("\r\n") { at + 2 } else { at + 1 };
        rest = Some(&left[after..]);
        Some(&left[..at])
    })
}

/// The first characters of a line trimmed of whitespace at both ends, reading no further into it than needed.
fn excerpt(chars: impl Iterator<Item = char>) -> String {
    let mut chars = chars.skip_while(|c| c.is_whitespace());
    let mut head: String = chars.by_ref().take(EXCERPT).collect();
    if chars.all(char::is_whitespace) {
        head.truncate(head.trim_end().len());
    }
    head
}

#[cfg(test)]
mod tests;
