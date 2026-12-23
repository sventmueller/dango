//! What the editor reads from a tree: the folds, the outline and the text objects, made on the worker that parsed it.

use ide_document::Text;
use ide_document::syntax::Fold;
use tree_sitter::{Query, Tree};

use crate::grammar::Grammar;
use crate::objects::TextObject;
use crate::outline::Symbol;

/// The folds, the symbols and the text objects of one revision of a document.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Structure {
    /// The ranges of lines that fold, by first line, one per first line and none of a single line.
    pub folds: Vec<Fold>,
    /// The symbols, each after the one it is inside.
    pub outline: Vec<Symbol>,
    /// The text objects of the Vim mode, ordered by where they begin.
    pub objects: Vec<TextObject>,
}

impl Structure {
    /// The structure of `tree`, a parse of `text` in `grammar`, with the text objects `objects` finds.
    pub(crate) fn of(grammar: Grammar, tree: &Tree, text: &Text, objects: Option<&Query>) -> Structure {
        Structure {
            folds: crate::folds::folds(grammar, tree, text),
            outline: crate::outline::outline(grammar, tree, text),
            objects: objects
                .map(|query| crate::objects::objects(query, tree, text))
                .unwrap_or_default(),
        }
    }
}
