//! Finding the pieces of other languages in a tree, such as a style sheet in HTML or a code fence in Markdown.

use std::ops::{ControlFlow, Range};
use std::time::Instant;

use ide_document::Text;
use tree_sitter::{Node, QueryCursor, QueryCursorOptions, StreamingIterator, Tree};

use super::MATCHES;
use super::queries::Embedded;
use crate::grammar::Grammar;
use crate::position::{bytes_of, line_at, text_of};

/// How many pieces one set of lines may hold; the rest is left to the lexer.
const MOST_PIECES: usize = 2_000;
/// How far around the lines, in bytes, pieces that make one text are gathered.
const REACH: usize = 32 * 1024;
/// How long the name of a language may be.
const LONGEST_NAME: usize = 64;

/// A text in another language, in one or more stretches of the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Piece {
    pub(super) grammar: Grammar,
    /// Its stretches, in order and apart.
    pub(super) ranges: Vec<tree_sitter::Range>,
    /// The pattern whose pieces make one text, for such a piece.
    pattern: Option<usize>,
}

impl Piece {
    /// The one stretch `bytes` of `text`.
    pub(super) fn of(grammar: Grammar, text: &Text, bytes: &Range<usize>) -> Option<Piece> {
        let point = |byte: usize| {
            let row = line_at(text, byte);
            tree_sitter::Point::new(row, byte - text.rope().line_to_byte(row))
        };
        fits(grammar, text, bytes).then(|| Piece {
            grammar,
            ranges: vec![tree_sitter::Range {
                start_byte: bytes.start,
                end_byte: bytes.end,
                start_point: point(bytes.start),
                end_point: point(bytes.end),
            }],
            pattern: None,
        })
    }

    pub(super) fn len(&self) -> usize {
        self.ranges.iter().map(|range| range.end_byte - range.start_byte).sum()
    }
}

#[derive(Debug, Default)]
pub(super) struct Found {
    pub(super) pieces: Vec<Piece>,
    /// The bytes of pieces in a language without a grammar here.
    pub(super) unknown: Vec<Range<usize>>,
    /// The bytes of pieces beyond the bounds.
    pub(super) beyond: Vec<Range<usize>>,
}

/// The pieces in `tree` that reach into the bytes `window`.
pub(super) fn find(embedded: &Embedded, tree: &Tree, text: &Text, window: &Range<usize>, deadline: Instant) -> Found {
    let mut found = Found::default();
    let mut watch = |_: &tree_sitter::QueryCursorState| {
        if Instant::now() > deadline {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    let combines = embedded.patterns.iter().any(|pattern| pattern.combined);
    let reach = if combines { REACH } else { 0 };
    let mut cursor = QueryCursor::new();
    cursor.set_byte_range(window.start.saturating_sub(reach)..window.end.saturating_add(reach));
    cursor.set_match_limit(MATCHES);
    let mut matches = cursor.matches_with_options(
        &embedded.query,
        tree.root_node(),
        |node: Node<'_>| bytes_of(text, node),
        QueryCursorOptions::new().progress_callback(&mut watch),
    );
    let mut count = 0;
    while let Some(each) = matches.next() {
        let Some(pattern) = embedded.patterns.get(each.pattern_index) else {
            continue;
        };
        let mut language = pattern.language;
        let mut ranges = Vec::new();
        for capture in each.captures() {
            if capture.index == embedded.content {
                stretches(capture.node, pattern.whole, &mut ranges);
            } else if Some(capture.index) == embedded.language && capture.node.byte_range().len() <= LONGEST_NAME {
                language = Grammar::named(&text_of(text, capture.node));
            }
        }
        let (Some(first), Some(last)) = (ranges.first(), ranges.last()) else {
            continue;
        };
        let whole = first.start_byte..last.end_byte;
        let seen = whole.start < window.end && window.start < whole.end;
        if !pattern.combined && !seen {
            continue;
        }
        count += 1;
        if count > MOST_PIECES {
            found.beyond.push(whole);
            continue;
        }
        match language.filter(|it| fits(*it, text, &whole)) {
            None => found.unknown.push(whole),
            Some(grammar) if pattern.combined => join(&mut found.pieces, grammar, each.pattern_index, ranges),
            Some(grammar) => found.pieces.push(Piece {
                grammar,
                ranges,
                pattern: None,
            }),
        }
    }
    found.pieces.retain_mut(in_order);
    found
}

/// Whether `grammar` can read the bytes `bytes` of `text`: PHP's takes all before an opening tag for HTML.
fn fits(grammar: Grammar, text: &Text, bytes: &Range<usize>) -> bool {
    if grammar != Grammar::Php {
        return true;
    }
    let rope = text.rope();
    let end = bytes.end.min(bytes.start + LONGEST_NAME).min(rope.len_bytes());
    rope.bytes_at(bytes.start.min(end))
        .take(end.saturating_sub(bytes.start))
        .collect::<Vec<u8>>()
        .windows(2)
        .any(|pair| pair == b"<?")
}

/// Adds the bytes of `node` to `ranges`, without those of the named nodes inside it unless `whole`.
fn stretches(node: Node<'_>, whole: bool, ranges: &mut Vec<tree_sitter::Range>) {
    let mut rest = node.range();
    if !whole {
        let mut cursor = node.walk();
        // Marks such as a bracket are text of the piece; only what has a name, as a quote's `>` does, is not.
        for child in node.named_children(&mut cursor) {
            let child = child.range();
            if rest.start_byte < child.start_byte {
                ranges.push(tree_sitter::Range {
                    end_byte: child.start_byte,
                    end_point: child.start_point,
                    ..rest
                });
            }
            rest.start_byte = child.end_byte;
            rest.start_point = child.end_point;
        }
    }
    if rest.start_byte < rest.end_byte {
        ranges.push(rest);
    }
}

/// Adds `ranges` to the piece the pattern `pattern` has in `grammar`.
fn join(pieces: &mut Vec<Piece>, grammar: Grammar, pattern: usize, ranges: Vec<tree_sitter::Range>) {
    let same = pieces
        .iter_mut()
        .find(|piece| piece.pattern == Some(pattern) && piece.grammar == grammar);
    match same {
        Some(piece) => piece.ranges.extend(ranges),
        None => pieces.push(Piece {
            grammar,
            ranges,
            pattern: Some(pattern),
        }),
    }
}

/// Puts the stretches of `piece` in order, dropping what lies over an earlier one; whether any is left.
fn in_order(piece: &mut Piece) -> bool {
    piece.ranges.sort_by_key(|range| (range.start_byte, range.end_byte));
    let mut end = 0;
    piece.ranges.retain(|range| {
        let apart = range.start_byte >= end;
        if apart {
            end = range.end_byte;
        }
        apart
    });
    !piece.ranges.is_empty()
}
