//! Tree-sitter's parse of an editor's document (E233).

use std::sync::{Arc, Mutex};

use ide_document::{Change, Revision, Text};
use ide_syntax::{GivenColours, Syntax};

use super::folds::Lines;

/// The text the next colours are for, as the thread that cuts them into lines has it.
pub(crate) type Latest = Arc<Mutex<Option<(Revision, Text)>>>;

/// An editor's parse, with its folds as the fold module reads them.
#[derive(Default)]
pub(crate) struct Parse {
    pub(crate) syntax: Syntax,
    /// The folds of the latest structure.
    pub(crate) folds: Option<Lines>,
    pub(crate) packaged: Packaged,
}

/// The colours of a document whose language comes from an installed package.
#[derive(Default)]
pub(crate) struct Packaged {
    /// Which package's; none for any other document.
    pub(crate) key: Option<ide_ui_lsp::ColourKey>,
    /// Counts the packages the document went through, so that an answer for an earlier one is dropped.
    pub(crate) number: u64,
    /// None until the grammar is loaded.
    pub(crate) colouring: Option<ide_ui_lsp::Colouring>,
    pub(crate) colours: GivenColours,
    /// The changes the grammar has not heard of yet.
    pub(crate) edits: Vec<Change>,
    pub(crate) latest: Latest,
}
