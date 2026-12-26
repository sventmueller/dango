//! Joining lines: the break between two of them goes with the blanks around it, and one space takes its place. Blank
//! lines among them go without a trace, and the indentation of the first line that says something stays.

use std::ops::Range;

use super::{Area, Edited, Scene};

/// What joining the rows of each of `blocks` does, a block of one row with the row below it; `None` when no line is
/// left to join.
pub(super) fn edit(area: &Area<'_>, scene: &Scene<'_>, blocks: &[Range<usize>]) -> Option<Edited> {
    let chains: Vec<Range<usize>> = blocks.iter().flat_map(|block| chains(area, block)).collect();
    if chains.is_empty() {
        return None;
    }
    let edits = area.in_utf16(chains.iter().flat_map(|chain| joints(area, chain)).collect());
    let selections = scene
        .selections
        .iter()
        .map(|selection| carried(&edits, selection.start)..carried(&edits, selection.end))
        .collect();
    let joined_before = |line: usize| {
        chains
            .iter()
            .map(|chain| (chain.end - 1).min(line).saturating_sub(chain.start))
            .sum::<usize>()
    };
    // What is joined to a fold's last line would be hidden with it, so such a fold opens.
    let reached = |last: usize| chains.iter().any(|chain| (chain.start..chain.end - 1).contains(&last));
    let folds = scene
        .folds
        .iter()
        .filter(|(_, last)| !reached(*last))
        .map(|(first, last)| (first - joined_before(*first), last - joined_before(*last)))
        .collect();
    Some(Edited {
        edits,
        selections,
        folds,
    })
}

/// The runs of lines of `block` that become one line each: the rows end to end, while the lines within a fold stay
/// apart.
fn chains(area: &Area<'_>, block: &Range<usize>) -> Vec<Range<usize>> {
    let mut rows = area.rows(block);
    if rows.len() == 1 && block.end < area.within.end {
        rows.push(area.row(block.end));
    }
    let end = rows.last().map_or(block.end, |row| row.end);
    let mut chains = Vec::new();
    let mut start = block.start;
    for row in rows.iter().filter(|row| row.len() > 1) {
        chains.push(start..row.start + 1);
        start = row.end - 1;
    }
    chains.push(start..end);
    chains.retain(|chain| chain.len() > 1);
    chains
}

/// The replacements, byte ranges in order, that make the lines `chain` one.
fn joints(area: &Area<'_>, chain: &Range<usize>) -> Vec<(Range<usize>, String)> {
    let last = chain.end - 1;
    let written: Vec<(usize, Range<usize>)> = chain
        .clone()
        .filter_map(|line| {
            let text = area.body(&(line..line + 1));
            let (start, trimmed) = (area.start(line) + text.len() - text.trim_start().len(), text.trim());
            (!trimmed.is_empty()).then(|| (line, start..start + trimmed.len()))
        })
        .collect();
    let (Some((first, _)), Some((final_line, _))) = (written.first(), written.last()) else {
        return vec![(area.end(chain.start)..area.end(last), String::new())];
    };
    let mut edits = Vec::new();
    if *first > chain.start {
        edits.push((area.start(chain.start)..area.start(*first), String::new()));
    }
    for pair in written.windows(2) {
        edits.push((pair[0].1.end..pair[1].1.start, " ".to_string()));
    }
    if *final_line < last {
        edits.push((area.end(*final_line)..area.end(last), String::new()));
    }
    edits
}

/// Where UTF-16 offset `at` is after `edits`; behind what took its place when it was replaced.
fn carried(edits: &[(Range<usize>, String)], at: usize) -> usize {
    let (mut gone, mut added) = (0, 0);
    for (range, text) in edits.iter().take_while(|(range, _)| range.start < at) {
        gone += range.end.min(at) - range.start;
        added += text.encode_utf16().count();
    }
    at + added - gone
}
