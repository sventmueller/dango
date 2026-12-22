//! What changed inside the lines of a diff (E344): the words that differ between a removed line and the added line
//! paired with it, and blocks of lines that moved elsewhere instead of being removed and added. Ranges are byte ranges
//! into the line texts given; each view maps them onto what it shows.

use std::collections::HashMap;
use std::ops::Range;
use std::time::Instant;

use similar::{Algorithm, DiffOp};

/// Lines longer than this, in characters, get no marks (E235).
pub const MAX_LINE_CHARS: usize = 10_000;

/// How many non-blank lines a block needs to count as moved.
pub const MIN_MOVED_LINES: usize = 3;

/// How many places of the other side one line is tried at as the start of a moved block, so that a file full of the
/// same line stays linear.
const MAX_CANDIDATES: usize = 32;

/// Pairs whose unchanged part is below this share of both lines were rewritten as a whole; marking their words would
/// mark nearly all of them.
const MIN_KEPT_SHARE: f64 = 0.3;

/// What a line of a diff is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Unchanged, or anything else that separates runs of changes, such as a hunk's border.
    Same,
    Removed,
    Added,
}

/// What a line has marked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Marks {
    /// The byte ranges of its text that differ from the line it pairs with, in order and apart.
    pub changed: Vec<Range<usize>>,
    /// The index of its counterpart on the other side when the line is part of a moved block.
    pub moved: Option<usize>,
}

impl Marks {
    /// Whether nothing is marked.
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.moved.is_none()
    }
}

/// The marks of `lines`, one for each, in their order. Work stops at `deadline`, which holds for the whole diff; the
/// lines not reached by then stay unmarked.
pub fn marks(lines: &[(Kind, &str)], deadline: Instant) -> Vec<Marks> {
    let mut marks = vec![Marks::default(); lines.len()];
    let usable: Vec<bool> = lines.iter().map(|(_, text)| !too_long(text)).collect();
    let groups = groups(lines);
    find_moves(lines, &usable, &groups, &mut marks, deadline);
    for (old, new) in pairs(lines, &usable, &marks) {
        if Instant::now() >= deadline {
            break;
        }
        if let Some((removed, added)) = changed_words(lines[old].1, lines[new].1, deadline) {
            marks[old].changed = removed;
            marks[new].changed = added;
        }
    }
    marks
}

fn too_long(text: &str) -> bool {
    text.len() > MAX_LINE_CHARS && text.chars().count() > MAX_LINE_CHARS
}

/// The run of changes each line belongs to, counted from 0; `None` for an unchanged line.
fn groups(lines: &[(Kind, &str)]) -> Vec<Option<usize>> {
    let mut group = 0;
    let mut previous_same = true;
    lines
        .iter()
        .map(|(kind, _)| {
            if *kind == Kind::Same {
                previous_same = true;
                return None;
            }
            if previous_same {
                group += 1;
                previous_same = false;
            }
            Some(group)
        })
        .collect()
}

/// The text a moved line is compared by: without indentation and trailing blanks.
fn key(text: &str) -> &str {
    text.trim()
}

/// Marks blocks of removed lines that come back as added lines in another run of changes. Lines in the same run are
/// a change in place, such as new indentation, not a move.
fn find_moves(
    lines: &[(Kind, &str)],
    usable: &[bool],
    groups: &[Option<usize>],
    marks: &mut [Marks],
    deadline: Instant,
) {
    let mut added: HashMap<&str, Vec<usize>> = HashMap::new();
    for (index, (kind, text)) in lines.iter().enumerate() {
        if *kind == Kind::Added && usable[index] && !key(text).is_empty() {
            added.entry(key(text)).or_default().push(index);
        }
    }
    if added.is_empty() {
        return;
    }
    let mut old = 0;
    while old < lines.len() {
        if Instant::now() >= deadline {
            return;
        }
        let (kind, text) = lines[old];
        if kind != Kind::Removed || !usable[old] || marks[old].moved.is_some() || key(text).is_empty() {
            old += 1;
            continue;
        }
        let candidates = added.get(key(text)).map_or(&[][..], Vec::as_slice);
        let best = candidates
            .iter()
            .filter(|&&new| groups[new] != groups[old] && marks[new].moved.is_none())
            .take(MAX_CANDIDATES)
            .map(|&new| (new, block_length(lines, usable, marks, old, new)))
            .filter(|&(_, (_, solid))| solid >= MIN_MOVED_LINES)
            .max_by_key(|&(new, (_, solid))| (solid, std::cmp::Reverse(new)));
        let Some((new, (length, _))) = best else {
            old += 1;
            continue;
        };
        for step in 0..length {
            marks[old + step].moved = Some(new + step);
            marks[new + step].moved = Some(old + step);
        }
        old += length;
    }
}

/// How many lines from `old` (removed) and `new` (added) on read the same without indentation, ending on a non-blank
/// one, and how many of them are not blank.
fn block_length(lines: &[(Kind, &str)], usable: &[bool], marks: &[Marks], old: usize, new: usize) -> (usize, usize) {
    let (mut length, mut solid, mut step, mut seen) = (0, 0, 0, 0);
    loop {
        let (o, n) = (old + step, new + step);
        let fits = |at: usize, kind: Kind| {
            lines.get(at).is_some_and(|line| line.0 == kind) && usable[at] && marks[at].moved.is_none()
        };
        if !fits(o, Kind::Removed) || !fits(n, Kind::Added) || key(lines[o].1) != key(lines[n].1) {
            return (length, solid);
        }
        step += 1;
        if !key(lines[o].1).is_empty() {
            seen += 1;
            length = step;
            solid = seen;
        }
    }
}

/// The removed and added lines that pair up in each run of changes, in order, leaving out moved lines.
fn pairs(lines: &[(Kind, &str)], usable: &[bool], marks: &[Marks]) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    let (mut removed, mut added) = (Vec::new(), Vec::new());
    let mut flush = |removed: &mut Vec<usize>, added: &mut Vec<usize>| {
        pairs.extend(removed.drain(..).zip(added.drain(..)));
    };
    for (index, (kind, _)) in lines.iter().enumerate() {
        let free = usable[index] && marks[index].moved.is_none();
        match kind {
            Kind::Same => flush(&mut removed, &mut added),
            Kind::Removed if !added.is_empty() => {
                flush(&mut removed, &mut added);
                if free {
                    removed.push(index);
                }
            }
            Kind::Removed if free => removed.push(index),
            Kind::Added if free => added.push(index),
            Kind::Removed | Kind::Added => {}
        }
    }
    flush(&mut removed, &mut added);
    pairs
}

/// Changed byte ranges of one line on each side.
type Changed = (Vec<Range<usize>>, Vec<Range<usize>>);

/// The changed byte ranges of `old` and of `new`; `None` when the lines share too little or the deadline passed.
fn changed_words(old: &str, new: &str, deadline: Instant) -> Option<Changed> {
    let old_tokens = tokens(old);
    let new_tokens = tokens(new);
    let old_words: Vec<&str> = old_tokens.iter().map(|r| &old[r.clone()]).collect();
    let new_words: Vec<&str> = new_tokens.iter().map(|r| &new[r.clone()]).collect();
    let ops = similar::capture_diff_slices_deadline(Algorithm::Myers, &old_words, &new_words, Some(deadline));
    if Instant::now() >= deadline {
        return None;
    }
    let (mut removed, mut added, mut kept) = (Vec::new(), Vec::new(), 0);
    for op in ops {
        let (old_range, new_range) = match op {
            DiffOp::Equal { old_index, len, .. } => {
                kept += old_tokens[old_index..old_index + len]
                    .iter()
                    .filter(|r| !old[(*r).clone()].trim().is_empty())
                    .map(|r| r.len())
                    .sum::<usize>();
                continue;
            }
            DiffOp::Delete { old_index, old_len, .. } => (old_index..old_index + old_len, 0..0),
            DiffOp::Insert { new_index, new_len, .. } => (0..0, new_index..new_index + new_len),
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => (old_index..old_index + old_len, new_index..new_index + new_len),
        };
        push_span(&mut removed, &old_tokens, old_range);
        push_span(&mut added, &new_tokens, new_range);
    }
    let solid = |text: &str| {
        text.chars()
            .filter(|c| !c.is_whitespace())
            .map(char::len_utf8)
            .sum::<usize>()
    };
    let total = solid(old) + solid(new);
    let share = if total == 0 {
        1.0
    } else {
        2.0 * kept as f64 / total as f64
    };
    if share < MIN_KEPT_SHARE {
        return None;
    }
    Some((join(old, removed), join(new, added)))
}

fn push_span(spans: &mut Vec<Range<usize>>, tokens: &[Range<usize>], range: Range<usize>) {
    if range.is_empty() {
        return;
    }
    spans.push(tokens[range.start].start..tokens[range.end - 1].end);
}

/// `spans` with neighbours that only whitespace parts joined into one.
fn join(text: &str, spans: Vec<Range<usize>>) -> Vec<Range<usize>> {
    let mut joined: Vec<Range<usize>> = Vec::with_capacity(spans.len());
    for span in spans {
        if let Some(last) = joined.last_mut()
            && text[last.end..span.start].trim().is_empty()
        {
            last.end = span.end;
        } else {
            joined.push(span);
        }
    }
    joined
}

/// The byte ranges of the words of `text`: runs of letters, digits and underscores, runs of whitespace, and each
/// other character alone.
fn tokens(text: &str) -> Vec<Range<usize>> {
    #[derive(PartialEq)]
    enum Class {
        Word,
        Space,
        Other,
    }
    let class = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            Class::Word
        } else if c.is_whitespace() {
            Class::Space
        } else {
            Class::Other
        }
    };
    let mut tokens: Vec<Range<usize>> = Vec::new();
    let mut previous: Option<Class> = None;
    for (at, c) in text.char_indices() {
        let current = class(c);
        let end = at + c.len_utf8();
        match tokens.last_mut() {
            Some(last) if previous.as_ref() == Some(&current) && current != Class::Other => last.end = end,
            _ => tokens.push(at..end),
        }
        previous = Some(current);
    }
    tokens
}

#[cfg(feature = "fuzzing")]
#[doc(hidden)]
/// Splits `bytes` into lines whose first character picks their kind and checks what [`marks`] makes of them.
pub fn fuzz(bytes: &[u8]) {
    let text = String::from_utf8_lossy(bytes);
    let lines: Vec<(Kind, &str)> = text
        .lines()
        .map(|line| match line.chars().next() {
            Some('-') => (Kind::Removed, &line[1..]),
            Some('+') => (Kind::Added, &line[1..]),
            _ => (Kind::Same, line),
        })
        .collect();
    let deadline = Instant::now() + std::time::Duration::from_millis(200);
    let marks = marks(&lines, deadline);
    assert_eq!(marks.len(), lines.len());
    for (index, mark) in marks.iter().enumerate() {
        let text = lines[index].1;
        let mut end = 0;
        for range in &mark.changed {
            assert!(range.start >= end && range.start < range.end && range.end <= text.len());
            assert!(text.is_char_boundary(range.start) && text.is_char_boundary(range.end));
            end = range.end;
        }
        if let Some(other) = mark.moved {
            assert_eq!(marks[other].moved, Some(index));
            assert_ne!(lines[other].0, lines[index].0);
        }
    }
}

#[cfg(test)]
mod tests;
