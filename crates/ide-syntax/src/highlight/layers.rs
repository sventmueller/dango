//! The trees of embedded pieces: the large ones are kept from one parse to the next, so that typing in a long script
//! parses only what changed of it.

use std::ops::{ControlFlow, Range};
use std::time::Instant;

use ide_document::Text;
use tree_sitter::{InputEdit, ParseOptions, Parser, Tree};

use super::pieces::Piece;
use crate::grammar::Grammar;

/// The least a piece holds, in bytes, for its tree to be kept; a smaller one is parsed as fast as it is found again.
const KEPT_BYTES: usize = 4 * 1024;
/// How many trees are kept.
const MOST_KEPT: usize = 32;
/// How much text of pieces one set of lines may have parsed, in bytes.
const MOST_BYTES: usize = 1 << 20;

/// The tree of a piece, in the places of the whole document.
#[derive(Debug, Clone)]
pub(crate) struct Layer {
    grammar: Grammar,
    pub(crate) tree: Tree,
}

impl Layer {
    pub(crate) fn edit(&mut self, edit: &InputEdit) {
        self.tree.edit(edit);
    }

    fn is_of(&self, piece: &Piece) -> bool {
        let ranges = self.tree.included_ranges();
        self.grammar == piece.grammar
            && ranges.len() == piece.ranges.len()
            && ranges
                .iter()
                .zip(&piece.ranges)
                .all(|(a, b)| (a.start_byte, a.end_byte) == (b.start_byte, b.end_byte))
    }
}

/// The trees while some lines are coloured.
pub(super) struct Layers {
    /// The trees of the last time, moved along the edits since.
    old: Vec<Layer>,
    kept: Vec<Layer>,
    /// The bytes that changed since the old trees were parsed.
    edited: Vec<Range<usize>>,
    /// The bytes of pieces whose colours an edit may have changed.
    stale: Vec<Range<usize>>,
    /// How much text may still be parsed.
    left: usize,
}

impl Layers {
    pub(super) fn new(old: Vec<Layer>, edited: Vec<Range<usize>>) -> Layers {
        Layers {
            old,
            kept: Vec::new(),
            edited,
            stale: Vec::new(),
            left: MOST_BYTES,
        }
    }

    /// The tree of `piece`; `None` when the pieces parsed so far used up the time or the text allowed.
    pub(super) fn parse(&mut self, piece: &Piece, text: &Text, deadline: Instant) -> Option<Tree> {
        if Instant::now() > deadline {
            return None;
        }
        let large = piece.len() >= KEPT_BYTES;
        if let Some(done) = self.kept.iter().find(|layer| large && layer.is_of(piece)) {
            return Some(done.tree.clone());
        }
        let touched = piece.ranges.iter().any(|range| self.is_edited(range));
        let old = self
            .old
            .iter()
            .position(|layer| large && layer.is_of(piece))
            .map(|at| self.old.swap_remove(at).tree);
        let tree = match old {
            Some(old) if !touched => old,
            old => {
                self.left = self.left.checked_sub(piece.len())?;
                let tree = parse(piece, text, old.as_ref(), deadline)?;
                match old {
                    Some(old) => self
                        .stale
                        .extend(old.changed_ranges(&tree).map(|range| range.start_byte..range.end_byte)),
                    None if touched => self
                        .stale
                        .extend(piece.ranges.iter().map(|range| range.start_byte..range.end_byte)),
                    None => {}
                }
                tree
            }
        };
        if large {
            self.kept.push(Layer {
                grammar: piece.grammar,
                tree: tree.clone(),
            });
        }
        Some(tree)
    }

    fn is_edited(&self, range: &tree_sitter::Range) -> bool {
        self.edited
            .iter()
            .any(|edit| edit.start <= range.end_byte && range.start_byte <= edit.end)
    }

    /// The trees to keep, those just used first, and the bytes whose colours became stale. An old tree the edits
    /// touched is gone, as its text moved on without it.
    pub(super) fn finish(mut self) -> (Vec<Layer>, Vec<Range<usize>>) {
        let mut kept = std::mem::take(&mut self.kept);
        let old = std::mem::take(&mut self.old);
        kept.extend(
            old.into_iter()
                .filter(|layer| !layer.tree.included_ranges().iter().any(|range| self.is_edited(range))),
        );
        kept.truncate(MOST_KEPT);
        (kept, self.stale)
    }
}

fn parse(piece: &Piece, text: &Text, old: Option<&Tree>, deadline: Instant) -> Option<Tree> {
    let mut parser = Parser::new();
    parser.set_language(&piece.grammar.language()).ok()?;
    parser.set_included_ranges(&piece.ranges).ok()?;
    let mut watch = |_: &tree_sitter::ParseState| {
        if Instant::now() > deadline {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    parser.parse_with_options(
        &mut crate::position::reader(text),
        old,
        Some(ParseOptions::new().progress_callback(&mut watch)),
    )
}
