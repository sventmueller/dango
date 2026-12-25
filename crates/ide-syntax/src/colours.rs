//! The colours of a document's lines as the main thread keeps them: they move along with each edit at once, and the
//! lines an edit may have coloured otherwise are due until the worker answers.

use std::ops::Range;

use ide_document::Change;

use crate::highlight::{LineSpans, Span};

/// How many lines are coloured at once away from the screen.
const LINES_AT_ONCE: usize = 500;

#[derive(Debug, Clone, Default)]
struct Line {
    spans: LineSpans,
    /// Its colours are known for the text it holds.
    done: bool,
}

/// The lines of one document; none until a worker answered for the first time.
#[derive(Debug, Default)]
pub(crate) struct Colours {
    lines: Vec<Line>,
}

impl Colours {
    /// Has a line for each of the `count` of the document, all due when it had another number of them.
    pub(crate) fn fit(&mut self, count: usize) {
        if self.lines.len() != count {
            self.lines = vec![Line::default(); count];
        }
    }

    pub(crate) fn line(&self, line: usize) -> Option<&[Span]> {
        self.lines.get(line)?.spans.as_deref()
    }

    pub(crate) fn edited(&mut self, change: &Change) {
        let (first, old_end) = (change.start.line, change.old_end.line);
        if old_end >= self.lines.len() || old_end < first {
            self.lines.clear();
            return;
        }
        let added = change.new_end.line.saturating_sub(first);
        let head = self.lines[first].spans.take();
        let tail = if old_end == first {
            head.clone()
        } else {
            self.lines[old_end].spans.take()
        };
        let start = column(change.start.utf16);
        let head: LineSpans = head.map(|spans| before(&spans, start));
        let tail: LineSpans =
            tail.map(|spans| after(&spans, column(change.old_end.utf16), column(change.new_end.utf16)));
        let mut fresh = vec![Line::default(); added + 1];
        if added == 0 {
            fresh[0].spans = head
                .zip(tail)
                .map(|(head, tail)| joined(&head, &tail, start, column(change.new_end.utf16), &change.text));
        } else {
            fresh[0].spans = head;
            fresh[added].spans = tail;
        }
        self.lines.splice(first..=old_end, fresh);
    }

    /// Marks `lines` due.
    pub(crate) fn stale(&mut self, lines: &Range<usize>) {
        let end = lines.end.min(self.lines.len());
        for line in &mut self.lines[lines.start.min(end)..end] {
            line.done = false;
        }
    }

    /// Takes the colours `painted` of the lines from `first` on; the lines that look otherwise than before.
    pub(crate) fn set(&mut self, first: usize, painted: Vec<LineSpans>) -> Vec<Range<usize>> {
        let mut changed: Vec<Range<usize>> = Vec::new();
        for (index, (line, spans)) in self.lines.iter_mut().skip(first).zip(painted).enumerate() {
            line.done = true;
            if line.spans == spans {
                continue;
            }
            line.spans = spans;
            let at = first + index;
            match changed.last_mut() {
                Some(range) if range.end == at => range.end = at + 1,
                _ => changed.push(at..at + 1),
            }
        }
        changed
    }

    /// The next lines to colour: those of `visible` first, then the ones after it and those before.
    pub(crate) fn due(&self, visible: &Range<usize>) -> Option<Range<usize>> {
        let count = self.lines.len();
        let from = visible.start.min(count);
        let first = self.first_due(from..count).or_else(|| self.first_due(0..from))?;
        let end = if visible.contains(&first) {
            visible.end.min(count)
        } else {
            (first + LINES_AT_ONCE).min(count)
        };
        let run = self.lines[first..end].iter().rposition(|line| !line.done)?;
        Some(first..first + run + 1)
    }

    fn first_due(&self, lines: Range<usize>) -> Option<usize> {
        let start = lines.start;
        self.lines[lines]
            .iter()
            .position(|line| !line.done)
            .map(|at| start + at)
    }
}

/// `lines` moved along `change`; those the change touched stay in as the lines it left.
pub(crate) fn moved(lines: &Range<usize>, change: &Change) -> Range<usize> {
    let (first, old_end, new_end) = (change.start.line, change.old_end.line, change.new_end.line);
    let place = |line: usize, touched: usize| {
        if line > old_end {
            line - old_end + new_end
        } else if line >= first {
            touched
        } else {
            line
        }
    };
    place(lines.start, first)..place(lines.end.saturating_sub(1).max(lines.start), new_end) + 1
}

fn column(utf16: usize) -> u32 {
    u32::try_from(utf16).unwrap_or(u32::MAX)
}

/// `spans` up to the column `end`.
pub(crate) fn before(spans: &[Span], end: u32) -> Box<[Span]> {
    spans
        .iter()
        .take_while(|span| span.start < end)
        .map(|span| Span {
            end: span.end.min(end),
            ..*span
        })
        .collect()
}

/// `spans` from the column `start` on, which is now the column `now`.
pub(crate) fn after(spans: &[Span], start: u32, now: u32) -> Box<[Span]> {
    let place = |column: u32| (column.max(start) - start).saturating_add(now);
    spans
        .iter()
        .filter(|span| span.end > start)
        .map(|span| Span {
            start: place(span.start),
            end: place(span.end),
            ..*span
        })
        .collect()
}

/// `head` and `tail` around the new text `text` in the columns `start..end`, which goes on in the colour it stands in:
/// inside a stretch, or typed at the end of a word.
fn joined(head: &[Span], tail: &[Span], start: u32, end: u32, text: &str) -> Box<[Span]> {
    let mut out: Vec<Span> = head.to_vec();
    let within = tail.first().filter(|next| next.start == end).copied();
    let word = text.chars().all(|c| c.is_alphanumeric() || c == '_');
    if let Some(last) = out.last_mut()
        && last.end == start
        && (word || within.is_some_and(|next| next.code == last.code))
    {
        last.end = end;
    }
    for span in tail {
        match out.last_mut() {
            Some(last) if last.end == span.start && last.code == span.code => last.end = span.end,
            _ => out.push(*span),
        }
    }
    out.into_boxed_slice()
}

#[cfg(test)]
mod tests;
