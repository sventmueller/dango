//! Typing help as edits for the view to make: brackets and quotes closed as they are typed and stepped over, a new
//! line indented like the one above, deeper after an opening bracket or block word, and lines indented anew by the same
//! rule, Tab and Shift-Tab over several lines, and lines commented out and in again.
//!
//! Every function works on a piece of the text and a selection in it, both in AppKit's UTF-16 units, and returns the
//! `Step` the view makes. The piece may be the whole text; what it must hold at least is said at each function. Lines
//! end at LF, CRLF and a lone CR, as for the document. With several carets the view asks once per caret, from the
//! last to the first, so the edits at the later carets do not move the earlier ones; only for `shift_lines` it hands over
//! all selections at once, as several may touch one line.

use std::ops::Range;

mod several;

pub use several::{Shifted, shift_lines};

/// What a key does to the text, in UTF-16 units of the piece it was worked out on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Only the caret moves, to this offset.
    Move(usize),
    /// `text` goes in as typed over the selection; then `select` is selected, or without it the caret stays after
    /// the text.
    Type {
        /// What goes in.
        text: String,
        select: Option<Range<usize>>,
    },
    /// `range` becomes `text` as typed, with the caret after it.
    Retype {
        /// What is typed over.
        range: Range<usize>,
        /// What goes in.
        text: String,
    },
    /// `range` becomes `text`, as an undo step of its own, and the new text is selected.
    Replace {
        /// What is replaced.
        range: Range<usize>,
        /// What it becomes.
        text: String,
    },
}

/// Pairs typed together; the closing one is stepped over when typed in front of itself.
const PAIRS: [(char, char); 6] = [('(', ')'), ('[', ']'), ('{', '}'), ('"', '"'), ('\'', '\''), ('`', '`')];

/// What typing `typed` over `selection` of `text` does, unless it goes in as it is: a closing bracket or quote in
/// front of itself is stepped over, an opening one wraps a selection or gets its closing one where nothing follows
/// that it would belong to, and a quote right after a letter or another quote stays single.
///
/// `text` holds at least the character before the selection, the selection and the character after it.
pub fn typed(text: &str, selection: Range<usize>, typed: char) -> Option<Step> {
    let (start, end) = (byte_of(text, selection.start), byte_of(text, selection.end));
    let next = text[end..].chars().next();
    if selection.is_empty() && next == Some(typed) && PAIRS.iter().any(|(_, close)| *close == typed) {
        return Some(Step::Move(selection.start + 1));
    }
    let (open, close) = PAIRS.iter().find(|(open, _)| *open == typed).copied()?;
    if !selection.is_empty() {
        return Some(Step::Type {
            text: format!("{open}{}{close}", &text[start..end]),
            select: Some(selection.start + 1..selection.end + 1),
        });
    }
    let free_after = next.is_none_or(|n| n.is_whitespace() || ")]},;".contains(n));
    let previous = text[..start].chars().next_back();
    let quote = open == close;
    if !free_after || (quote && previous.is_some_and(|p| p.is_alphanumeric() || p == open)) {
        return None;
    }
    let caret = selection.start + 1;
    Some(Step::Type {
        text: format!("{open}{close}"),
        select: Some(caret..caret),
    })
}

/// What Return over `selection` of `text` does: a new line with `ending`, indented like the line above, one `unit`
/// deeper after an opening bracket, a colon or a word of `blocks` that opens one; between a bracket pair the closing one
/// goes to a line of its own. A line that starts with a word closing a block, such as `end`, goes one `unit` back first
/// unless it already lies less deep than the line above it that is not blank.
///
/// `text` holds at least the line above the selection's that is not blank, the selection's line up to its start, the
/// selection and the character after it.
pub fn newline(text: &str, selection: Range<usize>, ending: &str, unit: &str, blocks: &Blocks) -> Step {
    let start = byte_of(text, selection.start);
    let line_start = text[..start].rfind(['\n', '\r']).map_or(0, |at| at + 1);
    let before = &text[line_start..start];
    let indent: String = before.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let opens = opens(before, blocks);
    let body = &before[indent.len()..];
    let above = last_written(&text[..line_start]).map_or(0, |line| indentation(line).len());
    if blocks.closes(body) && indent.len() >= above {
        let less = one_level_less(&indent, unit);
        if less != indent {
            let deeper = if opens { unit } else { "" };
            return Step::Retype {
                range: utf16_len(&text[..line_start])..selection.end,
                text: format!("{less}{body}{ending}{less}{deeper}"),
            };
        }
    }
    let next = text[byte_of(text, selection.end)..].chars().next();
    let closes = next.is_some_and(|n| "}])".contains(n));
    if opens && closes {
        let typed = format!("{ending}{indent}{unit}{ending}{indent}");
        let caret = selection.start + utf16_len(&typed) - utf16_len(&indent) - utf16_len(ending);
        Step::Type {
            text: typed,
            select: Some(caret..caret),
        }
    } else if opens {
        Step::Type {
            text: format!("{ending}{indent}{unit}"),
            select: None,
        }
    } else if blocks.leaves(body) {
        Step::Type {
            text: format!("{ending}{}", one_level_less(&indent, unit)),
            select: None,
        }
    } else {
        Step::Type {
            text: format!("{ending}{indent}"),
            select: None,
        }
    }
}

/// How a language marks blocks with words rather than brackets, which Return and reindenting follow as they follow
/// brackets.
#[derive(Debug, Clone, Copy, Default)]
pub struct Blocks {
    /// A line that starts with one of these opens a block, unless its last word is `end`.
    leading: &'static [&'static str],
    /// A line that ends with one of these opens a block; a Ruby block's `|parameters|` after it do not count.
    trailing: &'static [&'static str],
    /// A line that holds one of these anywhere opens a block, unless its last word is `end`.
    anywhere: &'static [&'static str],
    /// A line that starts with one of these closes the block above it.
    closing: &'static [&'static str],
    /// A line that starts with one of these is the last of its block, so the line after it goes one level out.
    leaving: &'static [&'static str],
    /// The marker of a line comment; a commented line opens nothing.
    comment: &'static str,
}

impl Blocks {
    /// The block words of the language splat calls `name`, or of files with the extension `name`; none for a language
    /// that marks its blocks with brackets alone.
    pub fn named(name: &str) -> Blocks {
        match name {
            "ruby" => Blocks {
                leading: &[
                    "def", "class", "module", "if", "unless", "while", "until", "case", "begin", "for", "else",
                    "elsif", "when", "rescue", "ensure",
                ],
                trailing: &["do"],
                closing: &["end", "else", "elsif", "when", "rescue", "ensure"],
                comment: "#",
                ..Blocks::default()
            },
            "bash" => Blocks {
                trailing: &["then", "do", "else"],
                closing: &["fi", "done", "esac", "else", "elif"],
                comment: "#",
                ..Blocks::default()
            },
            "lua" => Blocks {
                trailing: &["then", "do", "else", "repeat"],
                anywhere: &["function"],
                closing: &["end", "else", "elseif", "until"],
                comment: "--",
                ..Blocks::default()
            },
            "python" => Blocks {
                closing: &["else", "elif", "except", "finally"],
                leaving: &["return", "pass", "raise", "break", "continue"],
                comment: "#",
                ..Blocks::default()
            },
            _ => Blocks::default(),
        }
    }

    fn opens(&self, line: &str) -> bool {
        let line = line.trim();
        if line.is_empty() || (!self.comment.is_empty() && line.starts_with(self.comment)) {
            return false;
        }
        let mut ending = line;
        if let Some(open) = line.strip_suffix('|').and_then(|rest| rest.rfind('|')) {
            ending = line[..open].trim_end();
        }
        let open_ended = words(line).last() != Some("end");
        self.trailing.iter().any(|word| {
            ending
                .strip_suffix(word)
                .is_some_and(|rest| rest.chars().next_back().is_none_or(|c| !is_word(c)))
        }) || (open_ended && self.leading.iter().any(|word| starts_with_word(line, word)))
            || (open_ended && words(line).any(|word| self.anywhere.contains(&word)))
    }

    /// Whether `body`, a line without its indentation, starts with a word that closes a block.
    fn closes(&self, body: &str) -> bool {
        self.closing.iter().any(|word| starts_with_word(body, word))
    }

    /// Whether `body`, a line without its indentation, starts with a word that ends the block it is in.
    fn leaves(&self, body: &str) -> bool {
        self.leaving.iter().any(|word| starts_with_word(body, word))
    }
}

/// Whether a new line after `line` goes one level deeper: after an opening bracket, a colon or a block word.
fn opens(line: &str, blocks: &Blocks) -> bool {
    line.trim_end().ends_with(['{', '(', '[', ':']) || blocks.opens(line)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn words(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c: char| !is_word(c)).filter(|word| !word.is_empty())
}

fn starts_with_word(line: &str, word: &str) -> bool {
    line.strip_prefix(word)
        .is_some_and(|rest| rest.chars().next().is_none_or(|c| !is_word(c)))
}

/// The last line of `text` that is not blank, without its line break.
fn last_written(text: &str) -> Option<&str> {
    split_lines(text)
        .map(|line| line.trim_end_matches(['\n', '\r']))
        .filter(|line| !line.trim().is_empty())
        .last()
}

/// What Tab over `selection` of `text` does: one `unit` in place of a selection within a line, else each selected
/// line indented by `unit` but the blank ones.
///
/// `text` holds at least the whole lines the selection touches.
pub fn tab(text: &str, selection: Range<usize>, unit: &str) -> Step {
    let selected = &text[byte_of(text, selection.start)..byte_of(text, selection.end)];
    if !selected.contains(['\n', '\r']) {
        return Step::Type {
            text: unit.to_string(),
            select: None,
        };
    }
    let lines = lines_of(text, &selection);
    let indented: String = split_lines(&text[lines.clone()])
        .map(|line| {
            if line.trim().is_empty() {
                line.to_string()
            } else {
                format!("{unit}{line}")
            }
        })
        .collect();
    Step::Replace {
        range: utf16_range(text, lines),
        text: indented,
    }
}

/// What Shift-Tab changes: `range` of the text becomes `text`, then `select` of the text after it is selected; in
/// UTF-16 units of the piece it was worked out on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outdent {
    /// What is replaced.
    pub range: Range<usize>,
    /// What goes in.
    pub text: String,
    pub select: Range<usize>,
}

/// What Shift-Tab over `selection` of `text` does: each line it touches loses up to one `unit` of the white space it
/// starts with, a tab as wide as `unit`. A selection over several lines leaves blank lines alone and selects the new
/// lines, as `tab` does; one within a line moves with its text. `None` when no line starts with white space.
///
/// `text` holds at least the whole lines the selection touches.
pub fn untab(text: &str, selection: Range<usize>, unit: &str) -> Option<Outdent> {
    let lines = lines_of(text, &selection);
    let width = unit.chars().count().max(1);
    let selected = &text[byte_of(text, selection.start)..byte_of(text, selection.end)];
    let several = selected.contains(['\n', '\r']);
    let (mut outdented, mut first_cut) = (String::new(), None);
    for line in split_lines(&text[lines.clone()]) {
        if several && line.trim().is_empty() {
            outdented.push_str(line);
            continue;
        }
        let cut = cut_of(line, width);
        first_cut.get_or_insert(cut);
        outdented.push_str(&line[cut..]);
    }
    if outdented.len() == lines.len() {
        return None;
    }
    let range = utf16_range(text, lines);
    let select = if several {
        range.start..range.start + utf16_len(&outdented)
    } else {
        let cut = first_cut.unwrap_or_default();
        let moved = |at: usize| at.saturating_sub(cut).max(range.start);
        moved(selection.start)..moved(selection.end)
    };
    Some(Outdent {
        range,
        text: outdented,
        select,
    })
}

/// How long the white space is that one level of indentation, `width` columns, takes from the start of `line`.
fn cut_of(line: &str, width: usize) -> usize {
    let mut seen = 0;
    line.chars()
        .take_while(|&c| {
            let fits = seen < width && (c == ' ' || c == '\t');
            seen += if c == '\t' { width } else { 1 };
            fits
        })
        .count()
}

/// What Vim's `=` makes of the lines `selection` touches in `text`, by the rule of `newline`: each line indented like
/// the line above it that is not blank, one `unit` deeper after an opening bracket, a colon or a word of `blocks` that
/// opens one, and one `unit` less where it starts with a closing bracket or word; blank lines lose their white space.
///
/// `text` holds at least the whole lines the selection touches and those before them up to one that is not blank.
pub fn reindent(text: &str, selection: Range<usize>, unit: &str, blocks: &Blocks) -> Step {
    let lines = lines_of(text, &selection);
    let mut above = last_written(&text[..lines.start]).map(str::to_string);
    let mut indented = String::new();
    for line in split_lines(&text[lines.clone()]) {
        let content = line.trim_end_matches(['\n', '\r']);
        let (body, ending) = (content.trim_start(), &line[content.len()..]);
        if body.is_empty() {
            indented.push_str(ending);
            continue;
        }
        let mut indent = above.as_deref().map(indentation).unwrap_or_default().to_string();
        let left = above
            .as_deref()
            .filter(|above| !opens(above, blocks))
            .is_some_and(|above| blocks.leaves(above.trim_start()));
        if above.as_deref().is_some_and(|above| opens(above, blocks)) {
            indent.push_str(unit);
        }
        // Leaving a block already took the level a closing word would take: `else` after `return` lines up with its `if`.
        if left || body.starts_with(['}', ']', ')']) || blocks.closes(body) {
            indent = one_level_less(&indent, unit);
        }
        let line = format!("{indent}{body}");
        indented.push_str(&line);
        indented.push_str(ending);
        above = Some(line);
    }
    Step::Replace {
        range: utf16_range(text, lines),
        text: indented,
    }
}

/// `indent` without its last level: one `unit`, a tab, or as many spaces as `unit` is wide.
fn one_level_less(indent: &str, unit: &str) -> String {
    if let Some(less) = indent.strip_suffix(unit).or_else(|| indent.strip_suffix('\t')) {
        return less.to_string();
    }
    let spaces = indent.len() - indent.trim_end_matches(' ').len();
    indent[..indent.len() - spaces.min(unit.chars().count().max(1))].to_string()
}

/// What commenting the lines of `selection` in `text` out with the line comment `marker` does, or in again when every
/// one of them but the blank ones is a comment. Comments out at the indentation of the least indented line, with a
/// space after the marker, which commenting in takes away again.
///
/// `text` holds at least the whole lines the selection touches.
pub fn toggle_comment(text: &str, selection: Range<usize>, marker: &str) -> Step {
    let lines = lines_of(text, &selection);
    let content: Vec<&str> = split_lines(&text[lines.clone()]).collect();
    let written = || content.iter().filter(|line| !line.trim().is_empty());
    let commented = written().all(|line| line.trim_start().starts_with(marker));
    let indent = written()
        .map(|line| indentation(line).chars().count())
        .min()
        .unwrap_or(0);
    let changed: String = content
        .iter()
        .map(|line| {
            if line.trim().is_empty() {
                (*line).to_string()
            } else if commented {
                let start = indentation(line).len();
                let rest = &line[start + marker.len()..];
                format!("{}{}", &line[..start], rest.strip_prefix(' ').unwrap_or(rest))
            } else {
                let at = line.char_indices().nth(indent).map_or(line.len(), |(at, _)| at);
                format!("{}{marker} {}", &line[..at], &line[at..])
            }
        })
        .collect();
    Step::Replace {
        range: utf16_range(text, lines),
        text: changed,
    }
}

/// The white space a line starts with.
fn indentation(line: &str) -> &str {
    &line[..line.len() - line.trim_start().len()]
}

/// The lines of `text`, each with its line break.
fn split_lines(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let end = line_end(rest, 0);
        let (line, after) = rest.split_at(end);
        rest = after;
        Some(line)
    })
}

/// The byte range of the whole lines `selection` touches, as `NSString`'s `lineRangeForRange` gives it: with their
/// line breaks, and without the line a selection only reaches the start of.
fn lines_of(text: &str, selection: &Range<usize>) -> Range<usize> {
    let start = byte_of(text, selection.start);
    let first = text[..start].rfind(['\n', '\r']).map_or(0, |at| at + 1);
    let last = if selection.is_empty() {
        start
    } else {
        byte_of(text, selection.end - 1)
    };
    first..line_end(text, last)
}

/// The byte offset right after the line break of the line holding byte `at`, or the text's end.
fn line_end(text: &str, at: usize) -> usize {
    let Some(found) = text[at..].find(['\n', '\r']).map(|found| at + found) else {
        return text.len();
    };
    if text[found..].starts_with("\r\n") {
        found + 2
    } else {
        found + 1
    }
}

/// The byte offset of UTF-16 offset `utf16`, at the start of the character it falls into and at most the text's end.
fn byte_of(text: &str, utf16: usize) -> usize {
    let mut units = 0;
    for (at, c) in text.char_indices() {
        let next = units + c.len_utf16();
        if next > utf16 {
            return at;
        }
        units = next;
    }
    text.len()
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn utf16_range(text: &str, bytes: Range<usize>) -> Range<usize> {
    let start = utf16_len(&text[..bytes.start]);
    start..start + utf16_len(&text[bytes])
}

#[cfg(test)]
mod tests;
