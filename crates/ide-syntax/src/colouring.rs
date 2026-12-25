//! The colours of a document as its editor asks for them: a parse brings those of the lines on screen, and a
//! [`PaintJob`] after the other those of the rest, while an answer for an older revision only says which lines are due.

use std::ops::Range;

use ide_document::{Revision, Text};
use tree_sitter::Tree;

use crate::colours::{Colours, moved};
use crate::grammar::Grammar;
use crate::highlight::{Layer, Painted, Source, Span};
use crate::state::Syntax;

/// The work of colouring some lines of a parsed document, to run on a worker.
pub struct PaintJob {
    grammar: Grammar,
    generation: u64,
    revision: Revision,
    text: Text,
    tree: Tree,
    lines: Range<usize>,
    layers: Vec<Layer>,
}

impl PaintJob {
    pub fn run(self) -> Painted {
        let source = Source {
            grammar: self.grammar,
            tree: &self.tree,
            text: &self.text,
            time: crate::highlight::TIME_ELSEWHERE,
        };
        let (lines, stale, layers) = crate::highlight::paint(&source, &self.lines, self.layers, Vec::new());
        Painted {
            generation: self.generation,
            revision: self.revision,
            first: self.lines.start,
            lines,
            stale,
            layers,
            parsed: false,
        }
    }
}

impl Syntax {
    /// Whether the document's colours are kept, which costs a pass over each line; turning it off forgets them.
    pub fn set_coloured(&mut self, on: bool) {
        if on != self.colours.is_some() {
            self.colours = on.then(Colours::default);
            self.forget_layers();
        }
    }

    /// The colours the grammar gives `line`, moved along the edits since; `None` for one the lexer colours.
    pub fn line_colours(&self, line: usize) -> Option<&[Span]> {
        self.colours.as_ref()?.line(line)
    }

    /// The colouring to run for the revision `revision` of `text`, the lines `visible` first; `None` while one runs,
    /// until that revision is parsed, and once every line has its colours.
    pub fn paint(&mut self, text: &Text, revision: Revision, visible: &Range<usize>) -> Option<PaintJob> {
        let grammar = self.grammar?;
        let (parsed, tree) = self.tree.as_ref()?;
        if self.painting || *parsed != revision {
            return None;
        }
        let colours = self.colours.as_mut()?;
        colours.fit(text.line_count());
        let lines = colours.due(visible)?;
        self.painting = true;
        Some(PaintJob {
            grammar,
            generation: self.generation,
            revision,
            text: text.clone(),
            tree: tree.clone(),
            lines,
            layers: self.layers_of(revision),
        })
    }

    /// Takes the colours `painted` of the document that is now `text` at the revision `current`: the lines that look
    /// otherwise than before. Colours for an older revision are dropped, but the lines its parse found changed are due.
    pub fn take_painted(&mut self, painted: Painted, text: &Text, current: Revision) -> Vec<Range<usize>> {
        let trees = painted.layers.iter().map(|layer| layer.tree.clone());
        if painted.generation != self.generation {
            self.discarded.trees.extend(trees);
            return Vec::new();
        }
        if !painted.parsed {
            self.painting = false;
        }
        let Some(colours) = self.colours.as_mut() else {
            self.discarded.trees.extend(trees);
            return Vec::new();
        };
        if painted.revision == current {
            colours.fit(text.line_count());
        }
        for lines in &painted.stale {
            let later = self.pending.iter().filter(|change| change.revision > painted.revision);
            colours.stale(&later.fold(lines.clone(), |lines, change| moved(&lines, change)));
        }
        let changed = if painted.revision == current {
            colours.set(painted.first, painted.lines)
        } else {
            Vec::new()
        };
        if self.layers.as_ref().is_none_or(|(of, _)| *of <= painted.revision) {
            self.forget_layers();
            self.layers = Some((painted.revision, painted.layers));
        }
        changed
    }

    /// No worker took the colouring; the next edit or request asks again.
    pub fn paint_refused(&mut self) {
        self.painting = false;
    }

    /// The trees of embedded pieces, if they are those of `revision`.
    pub(crate) fn layers_of(&self, revision: Revision) -> Vec<Layer> {
        self.layers
            .as_ref()
            .filter(|(of, _)| *of == revision)
            .map(|(_, layers)| layers.clone())
            .unwrap_or_default()
    }

    /// Lets go of the trees of embedded pieces.
    pub(crate) fn forget_layers(&mut self) {
        if let Some((_, layers)) = self.layers.take() {
            self.discarded.trees.extend(layers.into_iter().map(|layer| layer.tree));
        }
    }
}

#[cfg(test)]
mod tests;
