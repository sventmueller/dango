//! What the editor reads from a tree: the folds, the outline and the text objects, made on the worker that parsed it.

use ide_document::Text;
use ide_document::syntax::Fold;
use tree_sitter::{Node, Query, Tree};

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

/// The document's line `byte` lies on.
pub(crate) fn line_at(text: &Text, byte: usize) -> usize {
    text.line_of(byte.min(text.rope().len_bytes()))
}

/// The line of the last character of `node`: a node that ends with its line break, as some comments do, ends on the
/// line the break closes.
pub(crate) fn last_line(text: &Text, node: Node<'_>) -> usize {
    let range = node.byte_range();
    let rope = text.rope();
    let mut end = range.end.min(rope.len_bytes());
    while end > range.start && matches!(rope.get_byte(end - 1), Some(b'\n' | b'\r')) {
        end -= 1;
    }
    line_at(text, end)
}

/// The UTF-16 offset of `byte`, or the end of the text past it.
pub(crate) fn utf16(text: &Text, byte: usize) -> usize {
    text.byte_to_utf16(byte).unwrap_or_else(|_| text.len_utf16())
}

pub(crate) fn text_of(text: &Text, node: Node<'_>) -> String {
    let range = node.byte_range();
    let rope = text.rope();
    let end = range.end.min(rope.len_bytes());
    let start = range.start.min(end);
    rope.get_byte_slice(start..end)
        .map(|slice| slice.to_string())
        .unwrap_or_default()
}
