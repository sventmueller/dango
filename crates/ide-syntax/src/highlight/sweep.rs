//! From captures over one another to stretches side by side: each place has the colour of the innermost capture, an
//! embedded language's over that of the text around it.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::ops::Range;

use ide_document::Text;
use ide_theme::Code;

use super::{LineSpans, Span};
use crate::position::{line_at, utf16};

/// Which of two captures over the same place counts, the greater: how deep its language is embedded, then where its
/// node starts and ends, then its pattern's place in the query.
type Rank = (u8, usize, Reverse<usize>, usize);

/// A captured stretch of the text.
#[derive(Debug, Clone)]
pub(super) struct Paint {
    pub(super) bytes: Range<usize>,
    pub(super) rank: Rank,
    /// `None` takes the colours below it away.
    pub(super) code: Option<Code>,
}

/// The spans of `lines` of `text` under `paints`; a line that `skipped` touches gets none of its own.
pub(super) fn lines(
    text: &Text,
    lines: &Range<usize>,
    paints: &mut Vec<Paint>,
    skipped: &[Range<usize>],
) -> Vec<LineSpans> {
    let mut out: Vec<Vec<Span>> = vec![Vec::new(); lines.len()];
    for (bytes, code) in flattened(std::mem::take(paints)) {
        spread(text, lines, &bytes, code, &mut out);
    }
    let mut out: Vec<LineSpans> = out.into_iter().map(|spans| Some(spans.into_boxed_slice())).collect();
    for bytes in skipped {
        let last = bytes.end.saturating_sub(1).max(bytes.start);
        for line in line_at(text, bytes.start)..=line_at(text, last) {
            if let Some(spans) = line.checked_sub(lines.start).and_then(|at| out.get_mut(at)) {
                *spans = None;
            }
        }
    }
    out
}

/// `paints` as stretches in order, none over another and none without a colour.
pub(super) fn flattened(paints: Vec<Paint>) -> Vec<(Range<usize>, Code)> {
    let mut edges: Vec<(usize, bool, usize)> = Vec::with_capacity(paints.len() * 2);
    for (index, paint) in paints.iter().enumerate() {
        edges.push((paint.bytes.start, true, index));
        edges.push((paint.bytes.end, false, index));
    }
    edges.sort_unstable();
    let mut open: BTreeMap<(Rank, usize), Option<Code>> = BTreeMap::new();
    let mut out: Vec<(Range<usize>, Code)> = Vec::new();
    let mut from = 0;
    for (at, opens, index) in edges {
        if at > from
            && let Some((_, Some(code))) = open.last_key_value()
        {
            match out.last_mut() {
                Some((range, last)) if range.end == from && last == code => range.end = at,
                _ => out.push((from..at, *code)),
            }
        }
        from = at;
        let Some(paint) = paints.get(index) else { continue };
        if opens {
            open.insert((paint.rank, index), paint.code);
        } else {
            open.remove(&(paint.rank, index));
        }
    }
    out
}

/// Adds the bytes `bytes` in `code` to the lines of `lines` they reach into.
pub(crate) fn spread(text: &Text, lines: &Range<usize>, bytes: &Range<usize>, code: Code, out: &mut [Vec<Span>]) {
    let rope = text.rope();
    let last = line_at(text, bytes.end.saturating_sub(1).max(bytes.start));
    for line in line_at(text, bytes.start)..=last {
        let Some(spans) = line.checked_sub(lines.start).and_then(|at| out.get_mut(at)) else {
            continue;
        };
        let line_start = rope.line_to_byte(line);
        let line_end = text.line_content(line).map_or(line_start, |content| content.end);
        let origin = utf16(text, line_start);
        let column = |byte: usize| u32::try_from(utf16(text, byte).saturating_sub(origin)).unwrap_or(u32::MAX);
        let (start, end) = (column(bytes.start.max(line_start)), column(bytes.end.min(line_end)));
        if start < end {
            spans.push(Span { start, end, code });
        }
    }
}
