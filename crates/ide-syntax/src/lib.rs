//! Tree-sitter's parse of a document, for its structure and not its colours (E233): the folds by syntax nodes, the
//! selection grown to the node around it and shrunk back, the outline of its symbols and the text objects of the Vim
//! mode (E373), in Rust, Go, TypeScript and TSX, JavaScript, Python and JSON.
//!
//! The colours stay with the document's own lexer and the language servers (E7). A [`Syntax`] keeps one document's
//! tree and the edits since; the parse runs elsewhere as a [`Job`], from the last tree edited along with the document,
//! and its [`Answer`] is tagged with the revision it parsed, so that an answer the document has moved past brings no
//! structure.

#![forbid(unsafe_code)]

mod folds;
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub mod fuzzing;
mod grammar;
mod objects;
mod outline;
mod parse;
mod position;
mod selection;
mod state;
mod structure;
#[cfg(test)]
mod tests;

pub use grammar::Grammar;
pub use objects::{ObjectKind, Place, TextObject};
pub use outline::{Kind, Symbol};
pub use parse::{Answer, Job};
pub use state::{Discarded, Syntax};
pub use structure::Structure;
