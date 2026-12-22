//! Parsing a document's text, from scratch or from the tree of an earlier revision and the edits since.

use std::sync::Arc;

use ide_document::{Change, Revision, Text};
use tree_sitter::{InputEdit, Parser, Point, Query, Tree};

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
    /// The structure the main thread holds now, which the answer is compared with here rather than there.
    pub(crate) last: Option<Arc<Structure>>,
    /// The grammar's query of text objects, once a parse compiled it.
    pub(crate) objects: Option<Arc<Query>>,
}

/// What a parse found, for the revision it parsed.
pub struct Answer {
    pub(crate) generation: u64,
    pub(crate) revision: Revision,
    pub(crate) tree: Option<Tree>,
    pub(crate) structure: Structure,
    /// Whether the folds are those of the structure the main thread held when the parse started.
    pub(crate) same_folds: bool,
    /// Whether the outline is that structure's.
    pub(crate) same_outline: bool,
    /// Whether the text objects are that structure's.
    pub(crate) same_objects: bool,
    /// The query of text objects, for the next parse.
    pub(crate) objects: Option<Arc<Query>>,
}

impl Job {
    pub fn revision(&self) -> Revision {
        self.revision
    }

    /// Parses, and finds the folds, the outline and the text objects in the tree.
    pub fn run(self) -> Answer {
        let old = self.old.map(|(mut tree, edits)| {
            for edit in &edits {
                tree.edit(edit);
            }
            tree
        });
        let tree = parse(self.grammar, &self.text, old.as_ref());
        let objects = self
            .objects
            .or_else(|| crate::objects::query(self.grammar).map(Arc::new));
        let structure = tree
            .as_ref()
            .map(|tree| Structure::of(self.grammar, tree, &self.text, objects.as_deref()))
            .unwrap_or_default();
        let same_folds = self.last.as_ref().is_some_and(|last| last.folds == structure.folds);
        let same_outline = self.last.as_ref().is_some_and(|last| last.outline == structure.outline);
        let same_objects = self.last.as_ref().is_some_and(|last| last.objects == structure.objects);
        Answer {
            generation: self.generation,
            revision: self.revision,
            tree,
            structure,
            same_folds,
            same_outline,
            same_objects,
            objects,
        }
    }
}

impl Answer {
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
