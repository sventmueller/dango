//! One document's parse as the main thread keeps it: the last tree, the edits made since, the parse running on a
//! worker and the structure of the current revision.

use std::ops::Range;
use std::sync::Arc;

use ide_document::{Change, Revision, Text};
use tree_sitter::Tree;

use crate::colours::Colours;
use crate::grammar::Grammar;
use crate::highlight::Layer;
use crate::parse::{Answer, Colouring, Job, input_edit};
use crate::selection::{Growth, grow};
use crate::structure::Structure;

/// A document's parse. Every edit goes in through [`Syntax::edited`]; [`Syntax::job`] hands out the next parse, which
/// runs elsewhere and comes back through [`Syntax::take`].
#[derive(Debug, Default)]
pub struct Syntax {
    pub(crate) grammar: Option<Grammar>,
    /// Raised whenever the grammar or the text start anew, so that an answer to an earlier parse is dropped.
    pub(crate) generation: u64,
    /// The latest tree and the revision it parsed.
    pub(crate) tree: Option<(Revision, Tree)>,
    /// The edits after the tree's revision, in order.
    pub(crate) pending: Vec<Change>,
    /// The revision a worker parses now.
    asked: Option<Revision>,
    /// The structure and the revision it belongs to.
    structure: Option<(Revision, Arc<Structure>)>,
    growth: Growth,
    /// A grammar whose parse failed, which this document no longer tries.
    failed: Option<Grammar>,
    pub(crate) discarded: Discarded,
    /// Whether the folds of the structure taken last differ from those of the one before.
    folds_moved: bool,
    /// The colours of its lines, while they are wanted.
    pub(crate) colours: Option<Colours>,
    /// Whether a worker colours lines now, beside any parse.
    pub(crate) painting: bool,
    /// The trees of embedded pieces and the revision they parsed.
    pub(crate) layers: Option<(Revision, Vec<Layer>)>,
}

/// The trees and structures a [`Syntax`] let go of, to be dropped on a worker: freeing the tree of a large document
/// takes milliseconds, and an incremental parse shares little with the old tree once the text holds errors.
#[derive(Default)]
pub struct Discarded {
    pub(crate) trees: Vec<Tree>,
    pub(crate) structures: Vec<Arc<Structure>>,
}

impl Discarded {
    pub fn is_empty(&self) -> bool {
        self.trees.is_empty() && self.structures.is_empty()
    }
}

impl std::fmt::Debug for Discarded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Discarded")
            .field("trees", &self.trees.len())
            .field("structures", &self.structures.len())
            .finish()
    }
}

impl Syntax {
    /// The grammar it parses in, if the language has one.
    pub fn grammar(&self) -> Option<Grammar> {
        self.grammar
    }

    /// Parses in `grammar` from now on; a different one starts from scratch.
    pub fn set_grammar(&mut self, grammar: Option<Grammar>) {
        let grammar = grammar.filter(|grammar| self.failed != Some(*grammar));
        if grammar != self.grammar {
            self.grammar = grammar;
            self.restart();
        }
    }

    /// Forgets the tree and what came from it, as when the whole text changed outside the edits handed in.
    pub fn restart(&mut self) {
        self.generation += 1;
        if let Some((_, tree)) = self.tree.take() {
            self.discarded.trees.push(tree);
        }
        self.pending.clear();
        self.asked = None;
        if let Some((_, structure)) = self.structure.take() {
            self.discarded.structures.push(structure);
        }
        self.growth.clear();
        self.painting = false;
        self.forget_layers();
        if let Some(colours) = self.colours.as_mut() {
            *colours = Colours::default();
        }
    }

    /// What it let go of since the last call, to drop where it costs the main thread nothing.
    pub fn discard(&mut self) -> Discarded {
        std::mem::take(&mut self.discarded)
    }

    pub fn edited(&mut self, change: &Change) {
        self.growth.clear();
        if let Some(colours) = self.colours.as_mut() {
            colours.edited(change);
        }
        if self.grammar.is_some() && (self.tree.is_some() || self.asked.is_some()) {
            self.pending.push(change.clone());
        }
    }

    /// The parse to run for the revision `revision` of `text`, unless one runs, the structure is current or the
    /// language has no grammar.
    pub fn job(&mut self, text: &Text, revision: Revision) -> Option<Job> {
        let grammar = self.grammar?;
        if self.asked.is_some() || self.is_current(revision) {
            return None;
        }
        let old = self
            .tree
            .as_ref()
            .map(|(_, tree)| (tree.clone(), self.pending.iter().map(input_edit).collect()));
        let layers = self
            .tree
            .as_ref()
            .map(|(parsed, _)| self.layers_of(*parsed))
            .unwrap_or_default();
        let colouring = self.colours.is_some().then(|| Colouring::new(layers));
        self.asked = Some(revision);
        Some(Job {
            grammar,
            generation: self.generation,
            revision,
            text: text.clone(),
            old,
            last: self.structure(),
            colouring,
        })
    }

    /// Takes the answer of a parse while the document is at revision `current`; whether it brought the structure of
    /// that revision. An answer to an older revision keeps its tree, for the next parse to start from, but not its
    /// structure. A structure equal to the last one keeps the last one's [`Arc`], which tells the caller that nothing
    /// built on it needs to change.
    pub fn take(&mut self, answer: Answer, current: Revision) -> bool {
        let Answer {
            generation,
            revision,
            tree,
            structure,
            same_folds,
            same_outline,
            same_objects,
        } = answer;
        let structure = Arc::new(structure);
        if generation != self.generation {
            self.discarded.trees.extend(tree);
            self.discarded.structures.push(structure);
            return false;
        }
        self.asked = None;
        let Some(tree) = tree else {
            self.discarded.structures.push(structure);
            self.lost();
            return false;
        };
        self.pending.retain(|change| change.revision > revision);
        if let Some((_, old)) = self.tree.replace((revision, tree)) {
            self.discarded.trees.push(old);
        }
        if revision != current {
            self.discarded.structures.push(structure);
            return false;
        }
        // The worker compared with the structure held when it started, which only an answer taken here replaces.
        let kept = match self.structure.take() {
            Some((_, old)) if same_folds && same_outline && same_objects => {
                self.discarded.structures.push(structure);
                old
            }
            Some((_, old)) => {
                self.discarded.structures.push(old);
                structure
            }
            None => structure,
        };
        self.folds_moved = !same_folds;
        self.structure = Some((revision, kept));
        true
    }

    /// The parse on the worker ended without an answer, as a panic in it does: the document goes without a parse
    /// rather than try the grammar again and again.
    pub fn lost(&mut self) {
        self.failed = self.grammar.take();
        self.restart();
    }

    /// No worker took the parse; the next edit or request asks again.
    pub fn refused(&mut self) {
        self.asked = None;
    }

    /// Whether the structure belongs to `revision`.
    pub fn is_current(&self, revision: Revision) -> bool {
        self.structure.as_ref().is_some_and(|(seen, _)| *seen == revision)
    }

    /// The latest tree, which may be a few edits old.
    #[cfg(any(test, feature = "fuzzing"))]
    pub(crate) fn tree(&self) -> Option<&Tree> {
        self.tree.as_ref().map(|(_, tree)| tree)
    }

    /// Whether the folds of the structure taken last differ from those of the structure before it.
    pub fn folds_moved(&self) -> bool {
        self.folds_moved
    }

    /// The latest structure, which may be a few edits old.
    pub fn structure(&self) -> Option<Arc<Structure>> {
        self.structure.as_ref().map(|(_, structure)| structure.clone())
    }

    /// The UTF-16 range of the node around `selection` in `text`, remembered to shrink back from; `None` without a
    /// tree or a larger node. A tree a few edits old is moved along them first, which is cheap.
    pub fn grow(&mut self, text: &Text, selection: Range<usize>) -> Option<Range<usize>> {
        let (_, tree) = self.tree.as_ref()?;
        let grown = if self.pending.is_empty() {
            grow(tree, text, selection.clone())
        } else {
            let mut tree = tree.clone();
            for change in &self.pending {
                tree.edit(&input_edit(change));
            }
            grow(&tree, text, selection.clone())
        }?;
        self.growth.grew(selection, grown.clone());
        Some(grown)
    }

    /// The selection `selection` grew from, if it is the last one grown.
    pub fn shrink(&mut self, selection: &Range<usize>) -> Option<Range<usize>> {
        self.growth.shrink(selection)
    }
}
