//! The colours of some lines of a document from its tree and the trees of the languages embedded in it (E552), worked
//! out on the worker. The work is bounded however many pieces a text holds: those beyond the bounds, and very long
//! lines, are left to the document's own lexer.

mod layers;
mod pieces;
mod queries;
mod sweep;

use std::cmp::Reverse;
use std::ops::{ControlFlow, Range};
use std::time::{Duration, Instant};

use ide_document::{Revision, Text};
use ide_theme::Code;
use tree_sitter::{Node, QueryCursor, QueryCursorOptions, StreamingIterator, Tree};

use crate::grammar::Grammar;
use crate::position::{bytes_of, line_at};
pub(crate) use layers::Layer;
use layers::Layers;
use pieces::Piece;
use sweep::Paint;
pub(crate) use sweep::spread;

/// Lines longer than this, as minified code has them, stay without the grammar's colours, as they do without the
/// lexer's.
const LONGEST_LINE: usize = 20_000;
/// How deep languages nest: a script in the HTML of a PHP file is two deep.
const DEEPEST: u8 = 3;
/// How long the colours of the lines on screen may take, which the structure waits for.
pub(crate) const TIME_ON_SCREEN: Duration = Duration::from_millis(250);
/// How long those of one set of other lines may take, which nothing waits for.
pub(crate) const TIME_ELSEWHERE: Duration = Duration::from_secs(1);
/// How many matches of a query may be open at once; beyond it the library drops the oldest.
const MATCHES: u32 = 512;
/// How many lines a node around a change may have for all of it to be coloured again.
const AROUND_LINES: usize = 60;
/// How many edits outside the lines on screen are looked at for the pieces they touch.
const MOST_EDITS: usize = 16;

/// A coloured stretch of one line, in UTF-16 columns of that line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    /// The column after the last.
    pub end: u32,
    pub code: Code,
}

/// A line's stretches in order, none over another; `None` for a line the grammar leaves to the lexer.
pub(crate) type LineSpans = Option<Box<[Span]>>;

/// The colours of some lines, for the revision they were worked out for.
pub struct Painted {
    pub(crate) generation: u64,
    pub(crate) revision: Revision,
    /// The first of the lines.
    pub(crate) first: usize,
    pub(crate) lines: Vec<LineSpans>,
    /// Lines whose colours an edit elsewhere may have changed.
    pub(crate) stale: Vec<Range<usize>>,
    pub(crate) layers: Vec<Layer>,
    /// Whether it comes from a parse rather than from a [`crate::PaintJob`].
    pub(crate) parsed: bool,
}

/// What the colours of a document are worked out from.
pub(crate) struct Source<'a> {
    pub(crate) grammar: Grammar,
    pub(crate) tree: &'a Tree,
    pub(crate) text: &'a Text,
    /// How long it may take.
    pub(crate) time: Duration,
}

/// The state of working out some lines.
struct Walk<'a> {
    text: &'a Text,
    layers: Layers,
    paints: Vec<Paint>,
    /// The bytes of what is left to the lexer.
    skipped: Vec<Range<usize>>,
    deadline: Instant,
}

/// The colours of `lines`, with the trees of embedded pieces and the lines that became stale through `edited`, the
/// bytes that changed since `layers` were parsed.
pub(crate) fn paint(
    source: &Source<'_>,
    lines: &Range<usize>,
    layers: Vec<Layer>,
    edited: Vec<Range<usize>>,
) -> (Vec<LineSpans>, Vec<Range<usize>>, Vec<Layer>) {
    let text = source.text;
    let lines = lines.start.min(text.line_count())..lines.end.min(text.line_count());
    let elsewhere: Vec<Range<usize>> = edited
        .iter()
        .filter(|range| {
            let line = line_at(text, range.start);
            !lines.contains(&line) || !lines.contains(&line_at(text, range.end))
        })
        .cloned()
        .collect();
    let everything = elsewhere.len() > MOST_EDITS;
    let mut walk = Walk {
        text,
        layers: Layers::new(layers, edited),
        paints: Vec::new(),
        skipped: Vec::new(),
        deadline: Instant::now() + source.time,
    };
    if !everything {
        for range in elsewhere {
            walk.layer(source.grammar, source.tree, &(range.start..range.end + 1), 0);
        }
    }
    walk.paints.clear();
    walk.skipped.clear();
    for part in short_lines(text, &lines, &mut walk.skipped) {
        walk.layer(source.grammar, source.tree, &part, 0);
    }
    let spans = sweep::lines(text, &lines, &mut walk.paints, &walk.skipped);
    let (layers, stale) = walk.layers.finish();
    let stale = if everything {
        std::iter::once(0..text.line_count()).collect()
    } else {
        stale.into_iter().map(|bytes| lines_of(text, &bytes)).collect()
    };
    (spans, stale, layers)
}

/// The `given` colours of the bytes `window` of `text` with those of the `embedded` stretches over them, as far as their
/// languages have a grammar here.
pub(crate) fn embed(
    text: &Text,
    window: &Range<usize>,
    given: impl IntoIterator<Item = (Range<usize>, Code)>,
    embedded: impl IntoIterator<Item = (Range<usize>, Grammar)>,
) -> Vec<(Range<usize>, Code)> {
    let mut walk = Walk {
        text,
        layers: Layers::new(Vec::new(), Vec::new()),
        paints: Vec::new(),
        skipped: Vec::new(),
        deadline: Instant::now() + TIME_ELSEWHERE,
    };
    for (bytes, code) in given {
        walk.paints.push(Paint {
            rank: (0, bytes.start, Reverse(bytes.end), 0),
            bytes,
            code: Some(code),
        });
    }
    for (bytes, grammar) in embedded {
        let part = bytes.start.max(window.start)..bytes.end.min(window.end);
        if part.is_empty() {
            continue;
        }
        let Some(piece) = Piece::of(grammar, text, &bytes) else {
            continue;
        };
        let Some(tree) = walk.layers.parse(&piece, text, walk.deadline) else {
            continue;
        };
        walk.paints.push(Paint {
            bytes: part.clone(),
            rank: (1, 0, Reverse(usize::MAX), 0),
            code: None,
        });
        walk.layer(grammar, &tree, &part, 1);
    }
    sweep::flattened(walk.paints)
}

/// The lines whose colours may differ between `old`, which was moved along the edits, and `new`: those of the changed
/// syntax and of the small nodes around it, since a pattern may colour a name for what stands beside it.
pub(crate) fn changed_lines(old: &Tree, new: &Tree, text: &Text) -> Vec<Range<usize>> {
    old.changed_ranges(new)
        .map(|range| {
            let mut lines = lines_of(text, &(range.start_byte..range.end_byte));
            let mut around = new
                .root_node()
                .descendant_for_byte_range(range.start_byte, range.end_byte);
            for _ in 0..3 {
                let Some(node) = around else { break };
                let wider = lines_of(text, &node.byte_range());
                if wider.len() > AROUND_LINES {
                    break;
                }
                lines = lines.start.min(wider.start)..lines.end.max(wider.end);
                around = node.parent();
            }
            lines
        })
        .collect()
}

fn lines_of(text: &Text, bytes: &Range<usize>) -> Range<usize> {
    line_at(text, bytes.start)..line_at(text, bytes.end) + 1
}

/// The bytes of `lines` without the lines too long to colour, which go to `long`.
fn short_lines(text: &Text, lines: &Range<usize>, long: &mut Vec<Range<usize>>) -> Vec<Range<usize>> {
    let rope = text.rope();
    let mut parts: Vec<Range<usize>> = Vec::new();
    for line in lines.clone() {
        let bytes = rope.line_to_byte(line)..rope.line_to_byte(line + 1);
        if bytes.len() > LONGEST_LINE {
            long.push(bytes);
            continue;
        }
        match parts.last_mut() {
            Some(part) if part.end == bytes.start => part.end = bytes.end,
            _ => parts.push(bytes),
        }
    }
    parts
}

impl Walk<'_> {
    /// Adds the colours `tree` and what is embedded in it give the bytes `window`.
    fn layer(&mut self, grammar: Grammar, tree: &Tree, window: &Range<usize>, depth: u8) {
        let asked = Instant::now();
        let compiled = queries::of(grammar);
        // Compiling happens once for all documents and is no part of the time these lines may take.
        self.deadline += asked.elapsed();
        let Some(compiled) = compiled else {
            self.skipped.push(window.clone());
            return;
        };
        if !self.colours(&compiled.colours, tree, window, depth) {
            self.skipped.push(window.clone());
            return;
        }
        let Some(embedded) = compiled.embedded.as_ref().filter(|_| depth < DEEPEST) else {
            return;
        };
        let found = pieces::find(embedded, tree, self.text, window, self.deadline);
        // Only a fence in a language unknown here has colours of the lexer's own to fall back on.
        if grammar == Grammar::Markdown {
            self.skipped.extend(found.unknown);
        }
        self.skipped.extend(found.beyond);
        for piece in found.pieces {
            let tree = self.layers.parse(&piece, self.text, self.deadline);
            // Each stretch on its own, so that no node of the piece colours what lies between two of them.
            for range in &piece.ranges {
                let part = range.start_byte.max(window.start)..range.end_byte.min(window.end);
                if part.start >= part.end {
                    continue;
                }
                match &tree {
                    Some(tree) => self.layer(piece.grammar, tree, &part, depth + 1),
                    None => self.skipped.push(part),
                }
            }
        }
    }

    /// Adds what `colours` finds in `tree` within `window`; false when it took too long.
    fn colours(&mut self, colours: &queries::Colours, tree: &Tree, window: &Range<usize>, depth: u8) -> bool {
        let (text, deadline) = (self.text, self.deadline);
        let mut late = false;
        let mut watch = |_: &tree_sitter::QueryCursorState| {
            late = Instant::now() > deadline;
            if late {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        };
        let mut cursor = QueryCursor::new();
        cursor.set_byte_range(window.clone());
        cursor.set_match_limit(MATCHES);
        let mut matches = cursor.matches_with_options(
            &colours.query,
            tree.root_node(),
            |node: Node<'_>| bytes_of(text, node),
            QueryCursorOptions::new().progress_callback(&mut watch),
        );
        while let Some(found) = matches.next() {
            let rank = colours.ranks.get(found.pattern_index).copied().unwrap_or(0);
            for capture in found.captures() {
                if Some(capture.index) == colours.lexer {
                    self.skipped.push(capture.node.byte_range());
                }
                let Some(code) = colours.codes.get(capture.index as usize).copied().flatten() else {
                    continue;
                };
                let node = capture.node.byte_range();
                let bytes = node.start.max(window.start)..node.end.min(window.end);
                if bytes.start < bytes.end {
                    self.paints.push(Paint {
                        bytes,
                        rank: (depth, node.start, Reverse(node.end), rank),
                        code,
                    });
                }
            }
        }
        drop(matches);
        !late
    }
}

#[cfg(test)]
mod tests;
