//! Where a text differs from an earlier version of it, by lines, read from both ropes without a copy of either
//! (E367), and again only around the lines edited since the last comparison.
//!
//! Lines end at LF, CRLF and a lone CR as everywhere in the document, an empty last line after a final break does not
//! count, and the kind of a break does not matter, so that CRLF against LF is no change.

use std::borrow::Cow;
use std::ops::Range;
use std::time::{Duration, Instant};

use similar::Algorithm;

use crate::edit::{Change, changed_runs};
use crate::text::Text;

/// How long one comparison may search before it settles for more changed lines than needed.
const DIFF_TIME: Duration = Duration::from_millis(150);

/// One place where the texts differ, between lines that are equal in both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineHunk {
    /// The lines of the old text it replaces; empty where lines were added.
    pub old: Range<usize>,
    /// The lines of the new text; empty where lines were removed: the place between lines.
    pub new: Range<usize>,
}

/// How many lines `text` has, without the empty one after a final line break.
pub fn line_total(text: &Text) -> usize {
    let rope = text.rope();
    let lines = rope.len_lines();
    if rope.line(lines - 1).len_bytes() == 0 {
        lines - 1
    } else {
        lines
    }
}

/// The bytes of the lines `lines` of `text`, their breaks included.
pub fn line_bytes(text: &Text, lines: Range<usize>) -> Range<usize> {
    let rope = text.rope();
    let at = |line: usize| rope.line_to_byte(line.min(rope.len_lines()));
    at(lines.start)..at(lines.end)
}

/// Where `new` differs from `old`, in the order of the text.
pub fn line_hunks(old: &Text, new: &Text) -> Vec<LineHunk> {
    line_hunks_within(old, 0..line_total(old), new, 0..line_total(new))
}

/// Where the lines `new_lines` of `new` differ from the lines `old_lines` of `old`, numbered in the whole texts.
fn line_hunks_within(old: &Text, old_lines: Range<usize>, new: &Text, new_lines: Range<usize>) -> Vec<LineHunk> {
    let a = keys(old, old_lines.clone());
    let b = keys(new, new_lines.clone());
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (a, b) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    if a.is_empty() && b.is_empty() {
        return Vec::new();
    }
    let deadline = Instant::now() + DIFF_TIME;
    let ops = similar::capture_diff_slices_deadline(Algorithm::Myers, a, b, Some(deadline));
    let (old_from, new_from) = (old_lines.start + prefix, new_lines.start + prefix);
    changed_runs(ops)
        .into_iter()
        .map(|(o, n)| LineHunk {
            old: old_from + o.start..old_from + o.end,
            new: new_from + n.start..new_from + n.end,
        })
        .collect()
}

/// What a comparison looks at in a line: its text without the break, and whether it has one.
#[derive(PartialEq, Eq, Hash)]
struct Key<'a> {
    content: Cow<'a, str>,
    ended: bool,
}

fn keys(text: &Text, lines: Range<usize>) -> Vec<Key<'_>> {
    if lines.is_empty() {
        return Vec::new();
    }
    let count = lines.len();
    text.rope()
        .lines_at(lines.start)
        .take(count)
        .map(|line| key(Cow::from(line)))
        .collect()
}

fn key(line: Cow<'_, str>) -> Key<'_> {
    let without = |line: &str| {
        let content = line.strip_suffix('\n').unwrap_or(line);
        content.strip_suffix('\r').unwrap_or(content).len()
    };
    let length = without(&line);
    let ended = length < line.len();
    let content = match line {
        Cow::Borrowed(line) => Cow::Borrowed(&line[..length]),
        Cow::Owned(mut line) => {
            line.truncate(length);
            Cow::Owned(line)
        }
    };
    Key { content, ended }
}

/// The lines edited since a comparison, as one region of the text now and how many lines the text gained or lost.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Touched {
    region: Option<(Range<usize>, isize)>,
}

impl Touched {
    /// Takes `change`, the next edit of the text, into the region, with a line on either side: a CR in front of an
    /// edit and an LF behind it join into one break.
    pub fn note(&mut self, change: &Change) {
        let start = change.start.line.saturating_sub(1);
        let old_end = change.old_end.line + 2;
        let new_end = change.new_end.line + 2;
        let shift = signed(new_end) - signed(old_end);
        self.region = Some(match self.region.take() {
            None => (start..new_end, shift),
            Some((region, lines)) => {
                let end = if region.end >= old_end {
                    usize::try_from(signed(region.end) + shift).unwrap_or(0)
                } else {
                    new_end
                };
                (region.start.min(start)..end.max(new_end), lines + shift)
            }
        });
    }

    /// Whether no edit came since the comparison.
    pub fn is_empty(&self) -> bool {
        self.region.is_none()
    }

    /// Where line `line` of the text now stood at the comparison, and whether an edit since touched it.
    pub fn back(&self, line: usize) -> (usize, bool) {
        match &self.region {
            None => (line, false),
            Some((region, _)) if line < region.start => (line, false),
            Some((region, lines)) if line >= region.end => (usize::try_from(signed(line) - lines).unwrap_or(0), false),
            Some((region, lines)) => {
                let end = usize::try_from(signed(region.end) - lines).unwrap_or(region.start);
                (line.min(end.saturating_sub(1)).max(region.start), true)
            }
        }
    }

    /// Whether lines `lines` of the text at the comparison lie in or right beside the edited region.
    pub fn touches(&self, lines: &Range<usize>) -> bool {
        let Some((region, shift)) = &self.region else {
            return false;
        };
        let end = usize::try_from(signed(region.end) - shift).unwrap_or(region.start);
        lines.start <= end && lines.end >= region.start
    }
}

fn signed(value: usize) -> isize {
    isize::try_from(value).unwrap_or(isize::MAX)
}

/// Where `new` differs from `old`, from `previous`, where an earlier version of `new` differed from `old`, and
/// `touched`, the lines edited since: only the edited lines and the hunks beside them are compared again, and the
/// whole texts where that would be most of them.
pub fn rediff(old: &Text, new: &Text, previous: &[LineHunk], touched: &Touched) -> Vec<LineHunk> {
    partial(old, new, previous, touched, true).unwrap_or_else(|| line_hunks(old, new))
}

/// `rediff` without its fallback; `bounded` gives up where the region would be most of the texts.
fn partial(old: &Text, new: &Text, previous: &[LineHunk], touched: &Touched, bounded: bool) -> Option<Vec<LineHunk>> {
    let Some((region, delta)) = touched.region.clone() else {
        return Some(previous.to_vec());
    };
    let (old_total, new_total) = (line_total(old), line_total(new));
    let from = region.start;
    let to = usize::try_from(signed(region.end) - delta).unwrap_or(from).max(from);
    let first = previous.partition_point(|h| h.new.end < from);
    let mut after = previous.partition_point(|h| h.new.start <= to).max(first);
    let window = &previous[first..after];
    let start = window.first().map_or(from, |h| h.new.start.min(from));
    let end = window.last().map_or(to, |h| h.new.end.max(to));
    let shift = |hunks: &[LineHunk]| -> isize { hunks.iter().map(|h| signed(h.old.len()) - signed(h.new.len())).sum() };
    let old_start = usize::try_from(signed(start) + shift(&previous[..first])).ok()?;
    let mut old_end = usize::try_from(signed(end) + shift(&previous[..after])).ok()?;
    let mut new_end = usize::try_from(signed(end) + delta).ok()?;
    // A region that reaches the last line may count the empty line after a final break, which the totals leave out.
    if old_end >= old_total || new_end >= new_total {
        (old_end, new_end, after) = (old_total, new_total, previous.len());
    }
    if old_start > old_end || start > new_end {
        return None;
    }
    let compared = (old_end - old_start) + (new_end - start);
    if bounded && compared * 2 > old_total + new_total {
        return None;
    }
    let mut hunks = previous[..first].to_vec();
    hunks.extend(line_hunks_within(old, old_start..old_end, new, start..new_end));
    let moved = |line: usize| usize::try_from(signed(line) + delta).unwrap_or(0);
    hunks.extend(previous[after..].iter().map(|h| LineHunk {
        old: h.old.clone(),
        new: moved(h.new.start)..moved(h.new.end),
    }));
    Some(hunks)
}

#[cfg(test)]
mod tests;
