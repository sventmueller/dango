//! Tree-sitter's parse of an editor's document (E233).

use ide_syntax::Syntax;

use super::folds::Lines;

/// An editor's parse, with its folds as the fold module reads them.
#[derive(Debug, Default)]
pub(crate) struct Parse {
    pub(crate) syntax: Syntax,
    /// The folds of the latest structure.
    pub(crate) folds: Option<Lines>,
}
