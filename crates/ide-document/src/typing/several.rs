//! Tab and Shift-Tab over several selections at once, where more than one may touch a line.

use std::collections::BTreeSet;
use std::ops::Range;

use super::{cut_of, split_lines, utf16_len};

/// What Tab or Shift-Tab over several selections changes, in UTF-16 units of the piece it was worked out on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shifted {
    /// Ranges that do not overlap with what takes their place, in the order of the text.
    pub edits: Vec<(Range<usize>, String)>,
    /// What is selected after the edits, one for each selection before them.
    pub selections: Vec<Range<usize>>,
}

struct Line<'a> {
    start: usize,
    text: &'a str,
}

/// What Tab over `selections` of `text` does when it goes `deeper`, else Shift-Tab: `tab` and `untab` at each, but a line
/// more than one of them touches moves by one `unit` only. `None` for a Tab when no selection holds a line break, as it
/// then only types.
///
/// `text` holds at least the whole lines the selections touch, which are sorted and do not overlap.
pub fn shift_lines(text: &str, selections: &[Range<usize>], unit: &str, deeper: bool) -> Option<Shifted> {
    let lines = lines(text);
    let touched: Vec<Touched> = selections.iter().map(|selection| touched(&lines, selection)).collect();
    if deeper && !touched.iter().any(|touched| touched.several) {
        return None;
    }
    let mut shifted = BTreeSet::new();
    for Touched { lines: range, several } in &touched {
        let blank = |index: &usize| lines[*index].text.trim().is_empty();
        if *several {
            shifted.extend(range.clone().filter(|index| !blank(index)));
        } else if !deeper {
            shifted.extend(range.clone());
        }
    }
    let width = unit.chars().count().max(1);
    let mut edits: Vec<(Range<usize>, String)> = shifted
        .into_iter()
        .filter_map(|index| {
            let Line { start, text } = lines[index];
            if deeper {
                return Some((start..start, unit.to_string()));
            }
            let cut = cut_of(text, width);
            (cut > 0).then(|| (start..start + cut, String::new()))
        })
        .collect();
    if deeper {
        let typed = selections.iter().zip(&touched).filter(|(_, touched)| !touched.several);
        edits.extend(typed.map(|(selection, _)| (selection.clone(), unit.to_string())));
        edits.sort_by_key(|(range, _)| (range.start, range.end));
    }
    let moves = Moves::new(&edits);
    let selections = selections
        .iter()
        .zip(&touched)
        .map(|(selection, Touched { lines: range, several })| {
            if *several {
                let end = lines.get(range.end).map_or_else(|| utf16_len(text), |line| line.start);
                moves.before(lines[range.start].start)..moves.before(end)
            } else if deeper {
                let caret = moves.after(selection.end);
                caret..caret
            } else {
                moves.before(selection.start)..moves.before(selection.end)
            }
        })
        .collect();
    Some(Shifted { edits, selections })
}

/// The lines of `text`, with the empty one behind a last line break.
fn lines(text: &str) -> Vec<Line<'_>> {
    let mut start = 0;
    let mut lines: Vec<Line> = split_lines(text)
        .map(|line| {
            let at = start;
            start += utf16_len(line);
            Line { start: at, text: line }
        })
        .collect();
    if text.is_empty() || text.ends_with(['\n', '\r']) {
        lines.push(Line { start, text: "" });
    }
    lines
}

/// The lines a selection touches, by their place, and whether it holds a line break.
struct Touched {
    lines: Range<usize>,
    several: bool,
}

fn touched(lines: &[Line], selection: &Range<usize>) -> Touched {
    let line_of = |at: usize| lines.partition_point(|line| line.start <= at).saturating_sub(1);
    let first = line_of(selection.start);
    if selection.is_empty() {
        return Touched {
            lines: first..first + 1,
            several: false,
        };
    }
    let Line { start, text } = lines[first];
    let content = start + utf16_len(text.trim_end_matches(['\n', '\r']));
    Touched {
        lines: first..line_of(selection.end - 1) + 1,
        several: selection.end > content,
    }
}

/// Where places of the text are after edits, which are in the order of the text.
struct Moves<'a> {
    edits: &'a [(Range<usize>, String)],
    /// How many code units went in and how many went out up to each edit.
    sums: Vec<(usize, usize)>,
}

impl<'a> Moves<'a> {
    fn new(edits: &'a [(Range<usize>, String)]) -> Self {
        let mut sums = vec![(0, 0)];
        let (mut added, mut removed) = (0, 0);
        for (range, text) in edits {
            added += utf16_len(text);
            removed += range.len();
            sums.push((added, removed));
        }
        Self { edits, sums }
    }

    /// Where `at` is, in front of what went in right there.
    fn before(&self, at: usize) -> usize {
        self.moved(at, |range| range.end < at || (range.end == at && !range.is_empty()))
    }

    /// Where `at` is, behind what went in right there.
    fn after(&self, at: usize) -> usize {
        self.moved(at, |range| range.end <= at)
    }

    fn moved(&self, at: usize, passed: impl Fn(&Range<usize>) -> bool) -> usize {
        let count = self.edits.partition_point(|(range, _)| passed(range));
        let at = self.edits.get(count).map_or(at, |(range, _)| at.min(range.start));
        let (added, removed) = self.sums[count];
        at + added - removed
    }
}
