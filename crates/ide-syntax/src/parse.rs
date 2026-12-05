//! Parsing a document's text, from scratch or from the tree of an earlier revision and the edits since.

use ide_document::{Change, Revision, Text};
use tree_sitter::{InputEdit, Parser, Point, Tree};

use crate::grammar::Grammar;
use crate::structure::Structure;

/// The work of one parse, to run on a worker: everything in it is a copy the main thread no longer changes.
pub struct Job {
    pub(crate) grammar: Grammar,
    pub(crate) generation: u64,
    pub(crate) revision: Revision,
    pub(crate) text: Text,
    /// The tree of an earlier revision with the edits that lead from its text to `text`.
    pub(crate) old: Option<(Tree, Vec<InputEdit>)>,
}

/// What a parse found, for the revision it parsed.
pub struct Answer {
    pub(crate) generation: u64,
    pub(crate) revision: Revision,
    pub(crate) tree: Option<Tree>,
    pub(crate) structure: Structure,
}

impl Job {
    /// The revision it parses.
    pub fn revision(&self) -> Revision {
        self.revision
    }

    /// Parses, and finds the folds and the outline in the tree.
    pub fn run(self) -> Answer {
        let old = self.old.map(|(mut tree, edits)| {
            for edit in &edits {
                tree.edit(edit);
            }
            tree
        });
        let tree = parse(self.grammar, &self.text, old.as_ref());
        let structure = tree
            .as_ref()
            .map(|tree| Structure::of(self.grammar, tree, &self.text))
            .unwrap_or_default();
        Answer {
            generation: self.generation,
            revision: self.revision,
            tree,
            structure,
        }
    }
}

impl Answer {
    /// The revision it was parsed from.
    pub fn revision(&self) -> Revision {
        self.revision
    }
}

/// The tree of `text` in `grammar`, reusing `old`, which must already be edited to match `text`.
pub(crate) fn parse(grammar: Grammar, text: &Text, old: Option<&Tree>) -> Option<Tree> {
    let mut parser = Parser::new();
    parser.set_language(&grammar.language()).ok()?;
    let rope = text.rope();
    let mut read = |byte: usize, _: Point| -> &[u8] {
        match rope.get_chunk_at_byte(byte) {
            Some((chunk, start, _, _)) if byte < rope.len_bytes() => &chunk.as_bytes()[byte - start..],
            _ => &[],
        }
    };
    parser.parse_with_options(&mut read, old, None)
}

/// `change` as Tree-sitter's edit. Rows and columns are the document's lines and byte columns, which differ from
/// Tree-sitter's own only after a lone CR; the ranges this crate reads are bytes, which are exact either way.
pub(crate) fn input_edit(change: &Change) -> InputEdit {
    let point = |p: &ide_document::Point| Point::new(p.line, p.utf8);
    InputEdit {
        start_byte: change.bytes.start,
        old_end_byte: change.bytes.end,
        new_end_byte: change.bytes.start + change.text.len(),
        start_position: point(&change.start),
        old_end_position: point(&change.old_end),
        new_end_position: point(&change.new_end),
    }
}
