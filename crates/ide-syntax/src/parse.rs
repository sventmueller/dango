//! Parsing a document's text, from scratch or from the tree of an earlier revision and the edits since.

use std::ops::Range;
use std::sync::Arc;

use ide_document::{Change, Revision, Text};
use tree_sitter::{InputEdit, Parser, Point, Tree};

use crate::grammar::Grammar;
use crate::highlight::{Layer, Painted, Source, changed_lines};
use crate::structure::Structure;

/// The lines a parse colours when nobody said which are on screen.
const FIRST_LINES: usize = 200;

/// What a parse colours beside its other work.
pub(crate) struct Colouring {
    pub(crate) lines: Range<usize>,
    /// The trees of embedded pieces of the same revision as the job's old tree.
    pub(crate) layers: Vec<Layer>,
}

impl Colouring {
    pub(crate) fn new(layers: Vec<Layer>) -> Colouring {
        Colouring {
            lines: 0..FIRST_LINES,
            layers,
        }
    }
}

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
    /// The colouring of the lines on screen, for a document that keeps its colours.
    pub(crate) colouring: Option<Colouring>,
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
}

impl Job {
    pub fn revision(&self) -> Revision {
        self.revision
    }

    /// Has the parse colour `lines` first.
    pub fn showing(mut self, lines: Range<usize>) -> Job {
        if let Some(colouring) = self.colouring.as_mut() {
            colouring.lines = lines;
        }
        self
    }

    /// Parses, and finds the folds, the outline and the text objects in the tree.
    pub fn run(self) -> Answer {
        self.run_painting(|_| {})
    }

    /// As [`Job::run`]; `painted` gets the colours of the lines on screen before the rest is worked out, if the
    /// document keeps its colours.
    pub fn run_painting(mut self, painted: impl FnOnce(Painted)) -> Answer {
        let mut edits = Vec::new();
        let old = self.old.take().map(|(mut tree, since)| {
            for edit in &since {
                tree.edit(edit);
            }
            edits = since;
            tree
        });
        let tree = parse(self.grammar, &self.text, old.as_ref());
        if let (Some(tree), Some(colouring)) = (tree.as_ref(), self.colouring.take()) {
            painted(self.paint(colouring, old.as_ref(), tree, &edits));
        }
        let structure = tree
            .as_ref()
            .map(|tree| Structure::of(self.grammar, tree, &self.text))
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
        }
    }

    fn paint(&self, colouring: Colouring, old: Option<&Tree>, tree: &Tree, edits: &[InputEdit]) -> Painted {
        let mut layers = colouring.layers;
        for layer in &mut layers {
            for edit in edits {
                layer.edit(edit);
            }
        }
        let source = Source {
            grammar: self.grammar,
            tree,
            text: &self.text,
            time: crate::highlight::TIME_ON_SCREEN,
        };
        let (lines, mut stale, layers) =
            crate::highlight::paint(&source, &colouring.lines, layers, edited_bytes(edits));
        match old {
            Some(old) => stale.extend(changed_lines(old, tree, &self.text)),
            None => stale.push(0..self.text.line_count()),
        }
        Painted {
            generation: self.generation,
            revision: self.revision,
            first: colouring.lines.start,
            lines,
            stale,
            layers,
            parsed: true,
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
    parser.parse_with_options(&mut crate::position::reader(text), old, None)
}

/// The bytes `edits` put in, each where the edits after it left them.
fn edited_bytes(edits: &[InputEdit]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::with_capacity(edits.len());
    for edit in edits {
        let place = |byte: usize| {
            if byte >= edit.old_end_byte {
                byte - edit.old_end_byte + edit.new_end_byte
            } else {
                byte.min(edit.start_byte)
            }
        };
        for range in &mut out {
            *range = place(range.start)..place(range.end).max(place(range.start));
        }
        out.push(edit.start_byte..edit.new_end_byte);
    }
    out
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
